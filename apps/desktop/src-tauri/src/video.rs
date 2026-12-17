//! Video tools: info and the FFmpeg operations (clip, mute, audio, join, subtitles, speed, rotate).

use std::path::{Path, PathBuf};
use std::time::Instant;

use refract_external::video_tools::{self as vt, ClipOptions, ClipTarget, JoinMode, SubsOptions, SubsSource};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::AppState;
use crate::jobs::Pool;

type CmdResult<T> = Result<T, String>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    duration: f64,
    width: u32,
    height: u32,
    has_audio: bool,
    size_bytes: u64,
}

#[tauri::command]
pub async fn video_info(path: String) -> CmdResult<VideoInfo> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = Path::new(&path);
        let i = vt::probe(p, &refract_core::CancelToken::new()).map_err(|e| e.to_string())?;
        Ok(VideoInfo {
            duration: i.duration,
            width: i.width,
            height: i.height,
            has_audio: i.audio.is_some(),
            size_bytes: std::fs::metadata(p).map(|m| m.len()).unwrap_or(0),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum VideoOp {
    #[serde(rename_all = "camelCase")]
    Clip {
        input: String,
        start: Option<String>,
        end: Option<String>,
        to: String,
        fps: Option<u32>,
        width: Option<u32>,
        fast: bool,
        looping: bool,
    },
    Mute {
        input: String,
    },
    Audio {
        input: String,
        to: String,
    },
    Join {
        inputs: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    Subs {
        input: String,
        srt: Option<String>,
        whisper: bool,
        model: Option<String>,
        language: Option<String>,
        font_size: u32,
        margin: u32,
    },
    Speed {
        input: String,
        factor: f64,
    },
    Rotate {
        input: String,
        angle: i32,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoRequest {
    /// Job id: progress events and `cancel_job` use it.
    id: String,
    #[serde(flatten)]
    op: VideoOp,
    #[serde(default)]
    output_dir: Option<String>,
    #[serde(default)]
    overwrite: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoDone {
    outputs: Vec<String>,
    output_bytes: Option<u64>,
    elapsed_ms: u64,
    /// Output extension, for the history badge.
    format: String,
    /// What was done, for the toast.
    summary: String,
}

#[derive(Serialize, Clone)]
struct Progress {
    id: String,
    progress: f32,
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// `<dir or input's folder>/<stem><suffix>.<ext>`, free of other jobs and of existing files.
fn out_path(pool: &Pool, input: &Path, suffix: &str, ext: &str, dir: Option<&Path>, overwrite: bool) -> PathBuf {
    let d = dir.map(Path::to_path_buf).or_else(|| input.parent().map(Path::to_path_buf)).unwrap_or_default();
    pool.reserve(&d.join(vt::derived_name(input, suffix, ext)), overwrite)
}

/// Run `f` writing to a reserved output; on failure release the reservation and remove the partial file.
fn guarded(
    pool: &Pool,
    out: PathBuf,
    f: impl FnOnce(&Path) -> refract_core::Result<String>,
) -> CmdResult<(PathBuf, String)> {
    match f(&out) {
        Ok(summary) => Ok((out, summary)),
        Err(e) => {
            pool.release(&out);
            let _ = std::fs::remove_file(&out);
            Err(e.to_string())
        }
    }
}

fn run_op(pool: &Pool, req: &VideoRequest, ctx: &refract_core::Ctx) -> CmdResult<(PathBuf, String)> {
    let dir = req.output_dir.as_deref().filter(|d| !d.is_empty()).map(PathBuf::from);
    let dir = dir.as_deref();
    let ow = req.overwrite;
    match &req.op {
        VideoOp::Clip { input, start, end, to, fps, width, fast, looping } => {
            let input = PathBuf::from(input);
            let target = ClipTarget::parse(to).ok_or("pick GIF, MP4 or WebM")?;
            let o = ClipOptions {
                start: start.clone(),
                end: end.clone(),
                target,
                fps: fps.unwrap_or(12),
                width: width.or((target == ClipTarget::Gif).then_some(480)),
                fast: *fast,
                looping: *looping,
                optimize: true,
            };
            vt::parse_range(start.as_deref(), end.as_deref()).map_err(|e| e.to_string())?;
            let out = out_path(pool, &input, "-clip", target.ext(), dir, ow);
            guarded(pool, out, |out| {
                vt::clip(&input, out, &o, ctx)?;
                Ok(format!("clip saved as {}", target.ext().to_uppercase()))
            })
        }
        VideoOp::Mute { input } => {
            let input = PathBuf::from(input);
            let ext = input.extension().and_then(|e| e.to_str()).unwrap_or("mp4").to_ascii_lowercase();
            let out = out_path(pool, &input, "-muted", &ext, dir, ow);
            guarded(pool, out, |out| vt::mute(&input, out, ctx).map(|_| "sound removed".into()))
        }
        VideoOp::Audio { input, to } => {
            let input = PathBuf::from(input);
            let ext = to.trim_start_matches('.').to_ascii_lowercase();
            let out = out_path(pool, &input, "", &ext, dir, ow);
            guarded(pool, out, |out| {
                vt::extract_audio(&input, out, ctx).map(|_| format!("audio saved as {}", ext.to_uppercase()))
            })
        }
        VideoOp::Join { inputs } => {
            let files: Vec<PathBuf> = inputs.iter().map(PathBuf::from).collect();
            let first = files.first().ok_or("nothing to join")?;
            let out = out_path(pool, first, "-joined", &vt::h264_ext(first), dir, ow);
            let n = files.len();
            guarded(pool, out, |out| {
                let mode = vt::join(&files, out, ctx)?;
                Ok(match mode {
                    JoinMode::Copied => format!("{n} videos joined without re-encoding"),
                    JoinMode::Reencoded => format!("{n} videos joined (re-encoded to H.264)"),
                })
            })
        }
        VideoOp::Subs { input, srt, whisper, model, language, font_size, margin } => {
            let input = PathBuf::from(input);
            let source = match (srt.as_deref().filter(|p| !p.is_empty()), whisper) {
                (Some(p), false) => SubsSource::File(PathBuf::from(p)),
                (_, true) => SubsSource::Whisper {
                    model: model.clone().unwrap_or_else(|| refract_external::whisper::DEFAULT_MODEL.to_string()),
                    language: language.clone().unwrap_or_else(|| "auto".into()),
                },
                _ => return Err("choose a subtitle file or generate one with Whisper".into()),
            };
            let o = SubsOptions { font_size: *font_size, margin: *margin };
            let out = out_path(pool, &input, "-subtitled", &vt::h264_ext(&input), dir, ow);
            guarded(pool, out, |out| vt::burn_subs(&input, &source, out, &o, ctx).map(|_| "subtitles burned in".into()))
        }
        VideoOp::Speed { input, factor } => {
            let input = PathBuf::from(input);
            let f = *factor;
            let label = format!("-{}x", f);
            let out = out_path(pool, &input, &label, "mp4", dir, ow);
            guarded(pool, out, |out| vt::speed(&input, out, f, ctx).map(|_| format!("{f}x speed")))
        }
        VideoOp::Rotate { input, angle } => {
            let input = PathBuf::from(input);
            let out = out_path(pool, &input, "-rotated", "mp4", dir, ow);
            guarded(pool, out, |out| vt::rotate(&input, out, *angle, ctx).map(|_| format!("rotated {angle} degrees")))
        }
    }
}

/// Run one video operation. Progress arrives as `video-progress` events; cancel with `cancel_job(id)`.
#[tauri::command]
pub async fn video_run(handle: AppHandle, state: State<'_, AppState>, req: VideoRequest) -> CmdResult<VideoDone> {
    let pool = state.pool.clone();
    let token = pool.token(&req.id);
    let task = tauri::async_runtime::spawn_blocking(move || {
        let scratch = std::env::temp_dir().join(format!("refract-video-{}-{}", std::process::id(), req.id));
        let _ = std::fs::create_dir_all(&scratch);
        let progress = |f: f32| {
            let _ = handle.emit("video-progress", Progress { id: req.id.clone(), progress: f });
        };
        let ctx = refract_core::Ctx::new(&progress, &token, &scratch);
        let started = Instant::now();
        let r = run_op(&pool, &req, &ctx);
        let _ = std::fs::remove_dir_all(&scratch);
        pool.forget(&req.id);
        let (out, summary) = r?;
        pool.release(&out);
        crate::watch::note_output(&out);
        Ok(VideoDone {
            output_bytes: std::fs::metadata(&out).ok().map(|m| m.len()),
            format: out.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default(),
            outputs: vec![s(&out)],
            elapsed_ms: started.elapsed().as_millis() as u64,
            summary,
        })
    });
    task.await.map_err(|e| e.to_string())?
}

/// Live example of a file name pattern for the settings screen.
#[tauri::command]
pub fn name_example(pattern: String, source: String, format: String) -> String {
    refract_core::naming::example_now(&pattern, &source, &format)
}

type ThumbCache = std::sync::Mutex<std::collections::HashMap<String, Vec<String>>>;

/// Small JPEG frames at evenly spaced times for the trim timeline, as data URLs. Cached per path + mtime + count.
#[tauri::command]
pub async fn video_thumbs(path: String, duration: f64, count: u32) -> CmdResult<Vec<String>> {
    use base64::Engine;
    static CACHE: std::sync::OnceLock<ThumbCache> = std::sync::OnceLock::new();
    tauri::async_runtime::spawn_blocking(move || {
        let count = count.clamp(1, 24) as usize;
        let mtime = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_millis());
        let key = format!("{path}|{mtime}|{count}");
        let cache = CACHE.get_or_init(Default::default);
        if let Some(hit) = cache.lock().unwrap().get(&key) {
            return Ok(hit.clone());
        }
        let exe = refract_core::tools::find("ffmpeg").ok_or("ffmpeg not found")?;
        let one = |i: usize| -> Option<String> {
            let at = duration * (i as f64 + 0.5) / count as f64;
            let mut cmd = refract_core::tools::command(&exe);
            cmd.args(["-v", "error", "-ss", &format!("{at:.3}"), "-i", &path]);
            cmd.args(["-frames:v", "1", "-vf", "scale=-2:64", "-q:v", "5", "-f", "image2pipe", "-c:v", "mjpeg", "-"]);
            let out = refract_core::tools::run("ffmpeg", cmd, &refract_core::CancelToken::new()).ok()?;
            (!out.stdout.is_empty()).then(|| {
                format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(&out.stdout))
            })
        };
        let frames: Vec<Option<String>> = std::thread::scope(|sc| {
            let hs: Vec<_> = (0..count).map(|i| sc.spawn(move || one(i))).collect();
            hs.into_iter().map(|h| h.join().ok().flatten()).collect()
        });
        let frames: Vec<String> = frames.into_iter().flatten().collect();
        if frames.is_empty() {
            return Err("no frames".to_string());
        }
        cache.lock().unwrap().insert(key, frames.clone());
        Ok(frames)
    })
    .await
    .map_err(|e| e.to_string())?
}
