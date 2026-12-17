//! `refract video`: clip, mute, audio, join, subtitles, speed and rotate (FFmpeg).

use anyhow::Result;
use refract_core::{CancelToken, Ctx, Error, unique_path};
use refract_external::video_tools::{
    self as vt, ClipOptions, ClipTarget, JoinMode, SubsOptions, SubsSource, derived_name,
};
use std::path::{Path, PathBuf};

use crate::UsageError;
use crate::cli::{VideoArgs, VideoSub};
use crate::ui::{self, human_size};

/// Returns the process exit code (0 ok, 1 failed, 130 cancelled).
pub fn run(a: &VideoArgs, cancel: &CancelToken) -> Result<i32> {
    let r = match &a.sub {
        VideoSub::Clip(x) => clip(x, cancel),
        VideoSub::Mute(x) => mute(x, cancel),
        VideoSub::Audio(x) => audio(x, cancel),
        VideoSub::Join(x) => join(x, cancel),
        VideoSub::Subs(x) => subs(x, cancel),
        VideoSub::Speed(x) => speed(x, cancel),
        VideoSub::Rotate(x) => rotate(x, cancel),
    };
    match r {
        Err(e) if matches!(e.downcast_ref::<Error>(), Some(Error::Cancelled)) => Ok(130),
        r => r.map(|_| 0),
    }
}

/// Run `f` with a scratch dir and a context that draws a one-line progress counter on a terminal.
fn with_ctx<T>(cancel: &CancelToken, f: impl FnOnce(&Ctx) -> refract_core::Result<T>) -> Result<T> {
    let scratch = std::env::temp_dir().join(format!("refract-video-{}", std::process::id()));
    std::fs::create_dir_all(&scratch)?;
    let tty = console::Term::stderr().is_term();
    let progress = move |p: f32| {
        if tty {
            eprint!("\r{:>3}%", (p * 100.0).round() as u32);
        }
    };
    let ctx = Ctx::new(&progress, cancel, &scratch);
    let r = f(&ctx);
    if tty {
        eprint!("\r    \r");
    }
    let _ = std::fs::remove_dir_all(&scratch);
    Ok(r?)
}

fn check_input(p: &Path) -> Result<()> {
    if !p.is_file() {
        return Err(UsageError(format!("{}: no such file", p.display())).into());
    }
    Ok(())
}

/// `--out`, or `<stem><suffix>.<ext>` next to the input (never an existing file).
fn target(out: &Option<PathBuf>, input: &Path, suffix: &str, ext: &str) -> Result<PathBuf> {
    match out {
        Some(p) if p.exists() => {
            Err(UsageError(format!("{} already exists; choose another name or remove it", p.display())).into())
        }
        Some(p) => Ok(p.clone()),
        None => {
            let dir = input.parent().map(Path::to_path_buf).unwrap_or_default();
            Ok(unique_path(&dir.join(derived_name(input, suffix, ext))))
        }
    }
}

fn input_ext(p: &Path, fallback: &str) -> String {
    p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_else(|| fallback.to_string())
}

fn size(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

/// Remove a half-written output after a failure.
fn cleanup_on_err<T>(r: Result<T>, out: &Path) -> Result<T> {
    if r.is_err() {
        let _ = std::fs::remove_file(out);
    }
    r
}

fn done(what: &str, out: &Path) {
    eprintln!("{} {}", ui::green(what), human_size(size(out)));
    println!("{}", out.display());
}

fn clip(a: &crate::cli::VideoClipArgs, cancel: &CancelToken) -> Result<()> {
    check_input(&a.file)?;
    let target_kind = match &a.to {
        Some(t) => {
            ClipTarget::parse(t).ok_or_else(|| UsageError(format!("--to must be gif, mp4 or webm, not '{t}'")))?
        }
        None => a
            .out
            .as_deref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .and_then(ClipTarget::parse)
            .unwrap_or(ClipTarget::Gif),
    };
    let o = ClipOptions {
        start: a.start.clone(),
        end: a.end.clone(),
        target: target_kind,
        fps: a.fps,
        width: a.width.or((target_kind == ClipTarget::Gif).then_some(480)),
        fast: a.fast,
        looping: !a.no_loop,
        optimize: !a.no_optimize,
    };
    vt::parse_range(a.start.as_deref(), a.end.as_deref()).map_err(|e| UsageError(e.to_string()))?;
    let out = target(&a.out, &a.file, "-clip", target_kind.ext())?;
    let r = with_ctx(cancel, |ctx| vt::clip(&a.file, &out, &o, ctx));
    cleanup_on_err(r, &out)?;
    done("clipped", &out);
    Ok(())
}

fn mute(a: &crate::cli::VideoOneArgs, cancel: &CancelToken) -> Result<()> {
    check_input(&a.file)?;
    let out = target(&a.out, &a.file, "-muted", &input_ext(&a.file, "mp4"))?;
    let r = with_ctx(cancel, |ctx| vt::mute(&a.file, &out, ctx));
    cleanup_on_err(r, &out)?;
    done("muted", &out);
    Ok(())
}

fn audio(a: &crate::cli::VideoAudioArgs, cancel: &CancelToken) -> Result<()> {
    check_input(&a.file)?;
    let ext = a.to.trim_start_matches('.').to_ascii_lowercase();
    if !vt::AUDIO_FORMATS.contains(&ext.as_str()) {
        return Err(UsageError(format!("--to must be one of {}", vt::AUDIO_FORMATS.join(", "))).into());
    }
    let out = target(&a.out, &a.file, "", &ext)?;
    let r = with_ctx(cancel, |ctx| vt::extract_audio(&a.file, &out, ctx));
    cleanup_on_err(r, &out)?;
    done("extracted audio", &out);
    Ok(())
}

fn join(a: &crate::cli::VideoJoinArgs, cancel: &CancelToken) -> Result<()> {
    for f in &a.files {
        check_input(f)?;
    }
    let first = &a.files[0];
    let out = target(&a.out, first, "-joined", &vt::h264_ext(first))?;
    let r = with_ctx(cancel, |ctx| vt::join(&a.files, &out, ctx));
    let mode = cleanup_on_err(r, &out)?;
    let how = match mode {
        JoinMode::Copied => "no re-encoding",
        JoinMode::Reencoded => "re-encoded to H.264/AAC, 30 fps",
    };
    eprintln!("{} {} videos ({how}), {}", ui::green("joined"), a.files.len(), human_size(size(&out)));
    println!("{}", out.display());
    Ok(())
}

fn subs(a: &crate::cli::VideoSubsArgs, cancel: &CancelToken) -> Result<()> {
    check_input(&a.file)?;
    let source = match &a.srt {
        Some(p) => {
            check_input(p)?;
            SubsSource::File(p.clone())
        }
        None => SubsSource::Whisper { model: a.model.clone(), language: a.language.clone() },
    };
    let o = SubsOptions { font_size: a.font_size, margin: a.margin };
    let out = target(&a.out, &a.file, "-subtitled", &vt::h264_ext(&a.file))?;
    let r = with_ctx(cancel, |ctx| vt::burn_subs(&a.file, &source, &out, &o, ctx));
    cleanup_on_err(r, &out)?;
    done("subtitled", &out);
    Ok(())
}

fn speed(a: &crate::cli::VideoSpeedArgs, cancel: &CancelToken) -> Result<()> {
    check_input(&a.file)?;
    let label = format!("-{}x", a.factor);
    let out = target(&a.out, &a.file, &label, "mp4")?;
    let r = with_ctx(cancel, |ctx| vt::speed(&a.file, &out, a.factor, ctx));
    cleanup_on_err(r, &out).map_err(|e| match e.downcast::<Error>() {
        Ok(e @ Error::InvalidOption { .. }) => UsageError(e.to_string()).into(),
        Ok(e) => e.into(),
        Err(e) => e,
    })?;
    done("changed speed", &out);
    Ok(())
}

fn rotate(a: &crate::cli::VideoRotateArgs, cancel: &CancelToken) -> Result<()> {
    check_input(&a.file)?;
    vt::rotate_filter(a.angle).map_err(|e| UsageError(e.to_string()))?;
    let out = target(&a.out, &a.file, "-rotated", "mp4")?;
    let r = with_ctx(cancel, |ctx| vt::rotate(&a.file, &out, a.angle, ctx));
    cleanup_on_err(r, &out)?;
    done("rotated", &out);
    Ok(())
}
