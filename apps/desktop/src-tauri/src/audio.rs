//! Audio tools: info and the FFmpeg operations (loudness, trim, fade, silence, adjust, join, split).

use std::path::{Path, PathBuf};
use std::time::Instant;

use refract_external::audio_tools::{
    self as at, ConvertOptions, FadeOptions, LoudnessTarget, NormalizeOptions, SilenceOptions, TrimOptions, suffix,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::AppState;
use crate::jobs::Pool;

type CmdResult<T> = Result<T, String>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioInfo {
    duration: Option<f64>,
    sample_rate: u32,
    channels: u32,
    size_bytes: u64,
}

#[tauri::command]
pub async fn audio_info(path: String) -> CmdResult<AudioInfo> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = Path::new(&path);
        let i = at::probe_audio(p, &refract_core::CancelToken::new()).map_err(|e| e.to_string())?;
        Ok(AudioInfo {
            duration: i.duration,
            sample_rate: i.sample_rate,
            channels: i.channels,
            size_bytes: std::fs::metadata(p).map(|m| m.len()).unwrap_or(0),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum AudioOp {
    /// `target`: streaming, podcast, broadcast or a LUFS number.
    Normalize {
        input: String,
        target: String,
    },
    Trim {
        input: String,
        start: Option<String>,
        end: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Fade {
        input: String,
        fade_in: f64,
        fade_out: f64,
    },
    #[serde(rename_all = "camelCase")]
    Silence {
        input: String,
        threshold_db: f64,
        min_duration: f64,
        edges_only: bool,
    },
    Volume {
        input: String,
        db: f64,
    },
    Speed {
        input: String,
        factor: f64,
    },
    Pitch {
        input: String,
        semitones: f64,
    },
    Channels {
        input: String,
        channels: u32,
    },
    Join {
        inputs: Vec<String>,
    },
    /// `every`: a length such as `5m`, `90` or `1:30`.
    Split {
        input: String,
        every: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioRequest {
    /// Job id: progress events and `cancel_job` use it.
    id: String,
    #[serde(flatten)]
    op: AudioOp,
    /// Output format (`mp3`, `m4a`, ...); the input's own when absent.
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    output_dir: Option<String>,
    #[serde(default)]
    overwrite: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoudnessOut {
    target: f64,
    input: f64,
    output: f64,
    input_true_peak: f64,
    output_true_peak: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDone {
    outputs: Vec<String>,
    output_bytes: Option<u64>,
    elapsed_ms: u64,
    format: String,
    summary: String,
    /// Set by the loudness tool.
    loudness: Option<LoudnessOut>,
}

#[derive(Serialize, Clone)]
struct Progress {
    id: String,
    progress: f32,
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn out_path(pool: &Pool, input: &Path, suffix: &str, ext: &str, dir: Option<&Path>, overwrite: bool) -> PathBuf {
    let d = dir.map(Path::to_path_buf).or_else(|| input.parent().map(Path::to_path_buf)).unwrap_or_default();
    pool.reserve(&d.join(at::derived_name(input, suffix, ext)), overwrite)
}

struct Outcome {
    outputs: Vec<PathBuf>,
    summary: String,
    loudness: Option<LoudnessOut>,
}

/// Run `f` writing to a reserved output; on failure release the reservation and remove the partial file.
fn guarded(
    pool: &Pool,
    out: PathBuf,
    f: impl FnOnce(&Path) -> refract_core::Result<(String, Option<LoudnessOut>)>,
) -> CmdResult<Outcome> {
    match f(&out) {
        Ok((summary, loudness)) => Ok(Outcome { outputs: vec![out], summary, loudness }),
        Err(e) => {
            pool.release(&out);
            let _ = std::fs::remove_file(&out);
            Err(e.to_string())
        }
    }
}

fn run_op(pool: &Pool, req: &AudioRequest, ctx: &refract_core::Ctx) -> CmdResult<Outcome> {
    let dir = req.output_dir.as_deref().filter(|d| !d.is_empty()).map(PathBuf::from);
    let dir = dir.as_deref();
    let ow = req.overwrite;
    let to = req.to.as_deref();
    let e = |e: refract_core::Error| e.to_string();
    // Simple one-input edits: pick name and extension, then run `f`.
    let edit = |input: &str, sfx: &str, f: &dyn Fn(&Path, &Path) -> refract_core::Result<String>| {
        let input = PathBuf::from(input);
        let ext = at::target_ext(&input, to).map_err(e)?;
        let out = out_path(pool, &input, sfx, &ext, dir, ow);
        guarded(pool, out, |out| f(&input, out).map(|m| (m, None)))
    };
    match &req.op {
        AudioOp::Normalize { input, target } => {
            let input = PathBuf::from(input);
            let o = NormalizeOptions { target: LoudnessTarget::parse(target).map_err(e)?, ..Default::default() };
            let ext = at::target_ext(&input, to).map_err(e)?;
            let out = out_path(pool, &input, suffix::NORMALIZED, &ext, dir, ow);
            guarded(pool, out, |out| {
                let r = at::normalize(&input, out, &o, ctx)?;
                let l = LoudnessOut {
                    target: r.target_lufs,
                    input: r.input_lufs,
                    output: r.output_lufs,
                    input_true_peak: r.input_true_peak,
                    output_true_peak: r.output_true_peak,
                };
                Ok((format!("{:.1} to {:.1} LUFS", r.input_lufs, r.output_lufs), Some(l)))
            })
        }
        AudioOp::Trim { input, start, end } => {
            let o = TrimOptions { start: start.clone(), end: end.clone() };
            edit(input, suffix::TRIMMED, &|i, out| at::trim(i, out, &o, ctx).map(|_| "trimmed".into()))
        }
        AudioOp::Fade { input, fade_in, fade_out } => {
            let o = FadeOptions { fade_in: *fade_in, fade_out: *fade_out };
            edit(input, suffix::FADED, &|i, out| at::fade(i, out, &o, ctx).map(|_| "fades added".into()))
        }
        AudioOp::Silence { input, threshold_db, min_duration, edges_only } => {
            let o =
                SilenceOptions { threshold_db: *threshold_db, min_duration: *min_duration, edges_only: *edges_only };
            edit(input, suffix::NOSILENCE, &|i, out| {
                at::remove_silence(i, out, &o, ctx).map(|_| "silence removed".into())
            })
        }
        AudioOp::Volume { input, db } => {
            edit(input, suffix::VOLUME, &|i, out| at::change_volume(i, out, *db, ctx).map(|_| format!("{db:+} dB")))
        }
        AudioOp::Speed { input, factor } => edit(input, suffix::SPEED, &|i, out| {
            at::change_speed(i, out, *factor, ctx).map(|_| format!("{factor}x speed"))
        }),
        AudioOp::Pitch { input, semitones } => edit(input, suffix::PITCH, &|i, out| {
            at::shift_pitch(i, out, *semitones, ctx).map(|_| format!("{semitones:+} semitones"))
        }),
        AudioOp::Channels { input, channels } => {
            let sfx = if *channels == 1 { suffix::MONO } else { suffix::STEREO };
            let o = ConvertOptions { channels: Some(*channels), sample_rate: None };
            edit(input, sfx, &|i, out| at::convert_audio(i, out, &o, ctx).map(|_| format!("{channels} channels")))
        }
        AudioOp::Join { inputs } => {
            let files: Vec<PathBuf> = inputs.iter().map(PathBuf::from).collect();
            let first = files.first().ok_or("nothing to join")?;
            let ext = at::target_ext(first, to).map_err(e)?;
            let out = out_path(pool, first, suffix::JOINED, &ext, dir, ow);
            let n = files.len();
            guarded(pool, out, |out| at::join(&files, out, ctx).map(|_| (format!("{n} files joined"), None)))
        }
        AudioOp::Split { input, every } => {
            let input = PathBuf::from(input);
            let every = at::parse_span(every).map_err(e)?;
            let ext = at::target_ext(&input, to).map_err(e)?;
            let d = dir.map(Path::to_path_buf).or_else(|| input.parent().map(Path::to_path_buf)).unwrap_or_default();
            let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "audio".into());
            let stem = at::split_stem(&d, &stem, &ext);
            let parts = at::split(&input, &d, &stem, &ext, every, ctx).map_err(e)?;
            let n = parts.len();
            Ok(Outcome { outputs: parts, summary: format!("{n} parts"), loudness: None })
        }
    }
}

/// Run one audio operation. Progress arrives as `audio-progress` events; cancel with `cancel_job(id)`.
#[tauri::command]
pub async fn audio_run(handle: AppHandle, state: State<'_, AppState>, req: AudioRequest) -> CmdResult<AudioDone> {
    let pool = state.pool.clone();
    let token = pool.token(&req.id);
    let task = tauri::async_runtime::spawn_blocking(move || {
        let scratch = std::env::temp_dir().join(format!("refract-audio-{}-{}", std::process::id(), req.id));
        let _ = std::fs::create_dir_all(&scratch);
        let progress = |f: f32| {
            let _ = handle.emit("audio-progress", Progress { id: req.id.clone(), progress: f });
        };
        let ctx = refract_core::Ctx::new(&progress, &token, &scratch);
        let started = Instant::now();
        let r = run_op(&pool, &req, &ctx);
        let _ = std::fs::remove_dir_all(&scratch);
        pool.forget(&req.id);
        let o = r?;
        for p in &o.outputs {
            pool.release(p);
            crate::watch::note_output(p);
        }
        let first = o.outputs.first().cloned().unwrap_or_default();
        Ok(AudioDone {
            output_bytes: std::fs::metadata(&first).ok().map(|m| m.len()),
            format: first.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default(),
            outputs: o.outputs.iter().map(|p| s(p)).collect(),
            elapsed_ms: started.elapsed().as_millis() as u64,
            summary: o.summary,
            loudness: o.loudness,
        })
    });
    task.await.map_err(|e| e.to_string())?
}
