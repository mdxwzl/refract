//! Whisper (whisper.cpp): speech → subtitles (SRT, `WebVTT`) or a plain transcript, fully offline.
//!
//! Pipeline: `FFmpeg` decodes the input to 16 kHz mono WAV, then `whisper-cli` transcribes it with a ggml model
//! from `<tools>/whisper/models/`.

use refract_core::{
    Availability, Backend, COST_HEAVY, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest, tools,
};
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

pub struct Whisper;

static SOURCES: &[&str] = &["mp3", "m4a", "aac", "ogg", "opus", "wav", "flac", "mp4", "mkv", "webm", "mov", "avi"];
static TARGETS: &[&str] = &["srt", "vtt", "txt"];

/// Models offered by the installer: `(name, approximate size in bytes)`.
pub const MODELS: &[(&str, u64)] =
    &[("tiny", 77_691_713), ("base", 147_951_465), ("small", 487_601_967), ("medium", 1_533_763_059)];
pub const DEFAULT_MODEL: &str = "base";

const LANGUAGES: &[(&str, &str)] = &[
    ("auto", "Detect automatically"),
    ("en", "English"),
    ("de", "German"),
    ("fr", "French"),
    ("es", "Spanish"),
    ("it", "Italian"),
    ("nl", "Dutch"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("ru", "Russian"),
    ("tr", "Turkish"),
    ("ja", "Japanese"),
    ("zh", "Chinese"),
];

/// Folder holding the ggml model files.
pub fn models_dir() -> Option<PathBuf> {
    tools::managed_dir().map(|d| d.join("whisper").join("models"))
}

/// Path of a model file (it may not exist).
pub fn model_path(name: &str) -> Option<PathBuf> {
    models_dir().map(|d| d.join(format!("ggml-{name}.bin")))
}

/// Whether the model's file is present and non-empty.
pub fn model_installed(name: &str) -> bool {
    model_path(name).and_then(|p| std::fs::metadata(p).ok()).is_some_and(|m| m.len() > 1_000_000)
}

/// Names of the installed models, smallest first.
pub fn installed_models() -> Vec<&'static str> {
    MODELS.iter().map(|(n, _)| *n).filter(|n| model_installed(n)).collect()
}

fn valid_model(name: &str) -> bool {
    MODELS.iter().any(|(n, _)| *n == name)
}

fn valid_language(l: &str) -> bool {
    l == "auto" || ((2..=3).contains(&l.len()) && l.chars().all(|c| c.is_ascii_lowercase()))
}

/// Threads for whisper: roughly the physical cores.
fn thread_count() -> usize {
    let n = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);
    if n >= 4 { n / 2 } else { n }.clamp(1, 16)
}

/// `FFmpeg` arguments that decode `input` to 16 kHz mono 16-bit WAV.
pub(crate) fn ffmpeg_args(input: &Path, wav: &Path) -> Vec<OsString> {
    let mut a: Vec<OsString> = ["-hide_banner", "-nostdin", "-v", "error", "-y", "-i"].iter().map(Into::into).collect();
    a.push(input.as_os_str().to_owned());
    a.extend(["-map", "0:a:0", "-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"].iter().map(OsString::from));
    a.push(wav.as_os_str().to_owned());
    a
}

/// `whisper-cli` arguments. `out_base` is the output path without extension (whisper appends it).
pub(crate) fn build_args(
    model: &Path,
    wav: &Path,
    out_base: &Path,
    to: &str,
    language: &str,
    translate: bool,
    threads: usize,
) -> Result<Vec<OsString>> {
    let flag = match to {
        "srt" => "-osrt",
        "vtt" => "-ovtt",
        "txt" => "-otxt",
        _ => return Err(Error::Unsupported(format!("Whisper cannot write {to}"))),
    };
    if !valid_language(language) {
        return Err(Error::InvalidOption {
            key: "language".into(),
            message: format!("'{language}' is not a language code (use auto, en, de, ...)"),
        });
    }
    let mut a: Vec<OsString> = vec!["-m".into(), model.as_os_str().to_owned(), "-f".into(), wav.as_os_str().to_owned()];
    a.extend(["-l".into(), language.into(), "-t".into(), threads.max(1).to_string().into(), "-pp".into(), flag.into()]);
    if translate {
        a.push("-tr".into());
    }
    a.push("-of".into());
    a.push(out_base.as_os_str().to_owned());
    Ok(a)
}

/// Percent from a whisper progress line (`whisper_print_progress_callback: progress =  15%`).
pub(crate) fn parse_progress(line: &str) -> Option<f32> {
    let rest = line.split("progress =").nth(1)?;
    let n: f32 = rest.trim().trim_end_matches('%').trim().parse().ok()?;
    Some((n / 100.0).clamp(0.0, 1.0))
}

/// `en` from `whisper_full_with_state: auto-detected language: en (p = 0.97)`.
pub(crate) fn parse_language(line: &str) -> Option<&str> {
    line.split("auto-detected language:").nth(1)?.split_whitespace().next()
}

/// Run whisper-cli, streaming its stderr for progress. Returns the stderr tail on failure.
fn run_whisper(exe: &Path, args: &[OsString], ctx: &Ctx, from: f32, to: f32) -> Result<()> {
    let mut cmd = tools::command(exe);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(|e| Error::tool("Whisper", format!("could not start: {e}")))?;
    let mut stdout = child.stdout.take().expect("piped");
    let mut stderr = child.stderr.take().expect("piped");
    let t_out = std::thread::spawn(move || {
        let mut sink = Vec::new();
        let _ = stdout.read_to_end(&mut sink);
    });
    let (tx, rx) = mpsc::channel::<String>();
    let t_err = std::thread::spawn(move || {
        let (mut buf, mut line) = ([0u8; 4096], Vec::<u8>::new());
        while let Ok(n) = stderr.read(&mut buf) {
            if n == 0 {
                break;
            }
            for &b in &buf[..n] {
                if b == b'\n' || b == b'\r' {
                    if !line.is_empty() && tx.send(String::from_utf8_lossy(&line).into_owned()).is_err() {
                        return;
                    }
                    line.clear();
                } else {
                    line.push(b);
                }
            }
        }
        if !line.is_empty() {
            let _ = tx.send(String::from_utf8_lossy(&line).into_owned());
        }
    });

    let mut tail: Vec<String> = Vec::new();
    let kill = |child: &mut std::process::Child| {
        let _ = child.kill();
        let _ = child.wait();
    };
    loop {
        if ctx.is_cancelled() {
            kill(&mut child);
            return Err(Error::Cancelled);
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => {
                if let Some(f) = parse_progress(&line) {
                    ctx.progress(from + (to - from) * f);
                } else {
                    if let Some(l) = parse_language(&line) {
                        tracing::info!("whisper detected language: {l}");
                    }
                    tail.push(line);
                    if tail.len() > 12 {
                        tail.remove(0);
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = loop {
        if ctx.is_cancelled() {
            kill(&mut child);
            return Err(Error::Cancelled);
        }
        match child.try_wait()? {
            Some(s) => break s,
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let _ = t_out.join();
    let _ = t_err.join();
    if !status.success() {
        let msg = crate::tail_lines(&tail.join("\n"), 5);
        return Err(Error::tool("Whisper", if msg.is_empty() { format!("exited with {status}") } else { msg }));
    }
    Ok(())
}

impl Backend for Whisper {
    fn id(&self) -> &'static str {
        "whisper"
    }
    fn name(&self) -> &'static str {
        "Whisper (whisper.cpp)"
    }
    fn availability(&self) -> Availability {
        // FFmpeg decodes the input, so it is needed as well.
        match crate::availability("whisper") {
            Availability::Ready => crate::availability("ffmpeg"),
            missing => missing,
        }
    }

    fn edges(&self) -> Vec<Edge> {
        // Marked `multi` so transcription is only ever the final step: otherwise every audio/video file would
        // also "convert" to docx/pdf/... through the transcript. It still writes exactly one file.
        crate::matrix(SOURCES, TARGETS, COST_HEAVY).into_iter().map(Edge::multi).collect()
    }

    fn options(&self, _from: &Format, _to: &Format) -> Vec<OptionSpec> {
        let labels: Vec<(String, String)> = MODELS
            .iter()
            .map(|(n, size)| {
                let mb = size / 1_000_000;
                let state = if model_installed(n) { "" } else { ", not installed" };
                (n.to_string(), format!("{n} ({mb} MB{state})"))
            })
            .collect();
        let values: Vec<(&str, &str)> = labels.iter().map(|(v, l)| (v.as_str(), l.as_str())).collect();
        vec![
            OptionSpec::choice("model", "Model", &values, DEFAULT_MODEL)
                .help("Bigger models are more accurate but slower. Install more in Settings."),
            OptionSpec::choice("language", "Spoken language", LANGUAGES, "auto"),
            OptionSpec::bool("translate", "Translate to English", false),
        ]
    }

    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        let exe = crate::tool_path("whisper")?;
        let ffmpeg = crate::tool_path("ffmpeg")?;
        let model = req.options.str_or("model", DEFAULT_MODEL).trim().to_ascii_lowercase();
        if !valid_model(&model) {
            return Err(Error::InvalidOption {
                key: "model".into(),
                message: format!("'{model}' is not a model (tiny, base, small, medium)"),
            });
        }
        let model_file = model_path(&model).ok_or_else(|| Error::tool("Whisper", "no data folder available"))?;
        if !model_installed(&model) {
            return Err(Error::tool(
                "Whisper",
                format!(
                    "the '{model}' model is not installed. Install it in Settings (Whisper) or run `refract tools install whisper --model {model}`"
                ),
            ));
        }
        let language = req.options.str_or("language", "auto").trim().to_ascii_lowercase();
        let translate = req.options.bool_or("translate", false);

        // 1. decode to 16 kHz mono WAV
        let wav = ctx.scratch.join("speech.wav");
        let mut cmd = tools::command(&ffmpeg);
        cmd.args(ffmpeg_args(req.input, &wav));
        ctx.check_cancel()?;
        if let Err(e) = tools::run("FFmpeg", cmd, ctx.cancel_token()) {
            return Err(match e {
                Error::Tool { message, .. } if message.contains("matches no streams") => {
                    Error::Unsupported("the input has no audio track".into())
                }
                e => e,
            });
        }
        ctx.progress(0.03);

        // 2. transcribe
        let base = ctx.scratch.join("transcript");
        let args = build_args(&model_file, &wav, &base, req.to.id, &language, translate, thread_count())?;
        run_whisper(&exe, &args, ctx, 0.03, 0.99)?;
        let produced = ctx.scratch.join(format!("transcript.{}", req.to.id));
        if !produced.is_file() {
            return Err(Error::tool("Whisper", "finished but produced no output file"));
        }
        let _ = std::fs::remove_file(&wav);
        crate::move_file(&produced, req.output)?;
        Ok(vec![req.output.to_path_buf()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strs(a: Vec<OsString>) -> Vec<String> {
        a.into_iter().map(|x| x.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn edges_known() {
        crate::testutil::assert_edges_known(&Whisper);
    }

    #[test]
    fn ffmpeg_command() {
        let a = strs(ffmpeg_args(Path::new("in.mp4"), Path::new("s/speech.wav")));
        assert!(a.windows(2).any(|w| w == ["-ar", "16000"]));
        assert!(a.windows(2).any(|w| w == ["-ac", "1"]));
        assert_eq!(a.last().unwrap(), "s/speech.wav");
    }

    #[test]
    fn whisper_command() {
        let a = strs(
            build_args(Path::new("m/ggml-base.bin"), Path::new("a.wav"), Path::new("s/t"), "srt", "de", true, 4)
                .unwrap(),
        );
        assert_eq!(
            a,
            ["-m", "m/ggml-base.bin", "-f", "a.wav", "-l", "de", "-t", "4", "-pp", "-osrt", "-tr", "-of", "s/t"]
        );
        let a = strs(build_args(Path::new("m"), Path::new("a"), Path::new("t"), "txt", "auto", false, 0).unwrap());
        assert!(a.contains(&"-otxt".to_string()) && !a.contains(&"-tr".to_string()));
        assert!(a.windows(2).any(|w| w == ["-t", "1"]));
        assert!(build_args(Path::new("m"), Path::new("a"), Path::new("t"), "vtt", "-x", false, 1).is_err());
        assert!(build_args(Path::new("m"), Path::new("a"), Path::new("t"), "docx", "en", false, 1).is_err());
    }

    #[test]
    fn progress_and_language_lines() {
        assert_eq!(parse_progress("whisper_print_progress_callback: progress =  15%"), Some(0.15));
        assert_eq!(parse_progress("whisper_print_progress_callback: progress = 100%"), Some(1.0));
        assert_eq!(parse_progress("whisper_init: loading model"), None);
        assert_eq!(parse_language("whisper_full_with_state: auto-detected language: en (p = 0.977)"), Some("en"));
        assert_eq!(parse_language("nothing"), None);
    }

    #[test]
    fn options_have_valid_defaults() {
        let from = refract_core::format::get("mp4").unwrap();
        let to = refract_core::format::get("srt").unwrap();
        let specs = Whisper.options(from, to);
        assert!(specs.iter().any(|s| s.key == "model"));
        assert!(specs.iter().any(|s| s.key == "language"));
        assert!(valid_language("auto") && valid_language("zh") && !valid_language("-l"));
        assert!(valid_model("small") && !valid_model("../x"));
    }
}
