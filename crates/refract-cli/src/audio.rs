//! `refract audio`: normalize, trim, fade, silence, volume, speed, pitch, mono/stereo, join and split (FFmpeg).

use anyhow::Result;
use refract_core::{CancelToken, Ctx, Error, unique_path};
use refract_external::audio_tools::{
    self as at, ConvertOptions, FadeOptions, LoudnessReport, LoudnessTarget, NormalizeOptions, SilenceOptions,
    TrimOptions, suffix,
};
use std::path::{Path, PathBuf};

use crate::UsageError;
use crate::cli::{AudioArgs, AudioOut, AudioSub};
use crate::ui::{self, human_size};

/// Returns the process exit code (0 ok, 1 failed, 130 cancelled).
pub fn run(a: &AudioArgs, cancel: &CancelToken) -> Result<i32> {
    let r = match &a.sub {
        AudioSub::Normalize(x) => normalize(x, cancel),
        AudioSub::Trim(x) => trim(x, cancel),
        AudioSub::Fade(x) => fade(x, cancel),
        AudioSub::Silence(x) => silence(x, cancel),
        AudioSub::Volume(x) => volume(x, cancel),
        AudioSub::Speed(x) => speed(x, cancel),
        AudioSub::Pitch(x) => pitch(x, cancel),
        AudioSub::Mono(x) => channels(x, 1, cancel),
        AudioSub::Stereo(x) => channels(x, 2, cancel),
        AudioSub::Join(x) => join(x, cancel),
        AudioSub::Split(x) => split(x, cancel),
    };
    match r {
        Err(e) if matches!(e.downcast_ref::<Error>(), Some(Error::Cancelled)) => Ok(130),
        r => r.map(|_| 0),
    }
}

/// Run `f` with a scratch dir and a context that draws a one-line progress counter on a terminal.
fn with_ctx<T>(cancel: &CancelToken, f: impl FnOnce(&Ctx) -> refract_core::Result<T>) -> Result<T> {
    let scratch = std::env::temp_dir().join(format!("refract-audio-{}", std::process::id()));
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

/// Mistakes of the user (bad option values, unknown formats) become usage errors.
fn classify(e: anyhow::Error) -> anyhow::Error {
    match e.downcast::<Error>() {
        Ok(e @ (Error::InvalidOption { .. } | Error::Unsupported(_))) => UsageError(e.to_string()).into(),
        Ok(e) => e.into(),
        Err(e) => e,
    }
}

fn usage<T>(r: refract_core::Result<T>) -> Result<T> {
    r.map_err(|e| classify(e.into()))
}

/// Extension of the result: from `-o`, else `--to`, else the input's format.
fn out_ext(o: &AudioOut, input: &Path) -> Result<String> {
    match &o.out {
        Some(p) => {
            if p.extension().is_none() {
                return Err(
                    UsageError("the output file needs an extension (mp3, m4a, opus, ogg, flac, wav)".into()).into()
                );
            }
            usage(at::target_ext(p, None).and_then(|_| {
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                at::codec_args(ext).map(|_| ext.to_ascii_lowercase())
            }))
        }
        None => usage(at::target_ext(input, o.to.as_deref())),
    }
}

/// Destination before the "never overwrite" step: `-o`, else `<dir>/<--name pattern>` or `<dir>/<stem><suffix>`.
fn base_target(o: &AudioOut, input: &Path, suffix: &str, ext: &str) -> Result<PathBuf> {
    if let Some(p) = &o.out {
        return Ok(p.clone());
    }
    if let Some(d) = &o.out_dir {
        std::fs::create_dir_all(d)?;
    }
    let dir = o.out_dir.as_deref();
    Ok(match o.name.as_deref().filter(|p| !p.trim().is_empty()) {
        Some(pattern) => crate::convert::named_output(input, ext, dir, pattern, 1),
        None => {
            let d =
                dir.map(Path::to_path_buf).unwrap_or_else(|| input.parent().map(Path::to_path_buf).unwrap_or_default());
            d.join(at::derived_name(input, suffix, ext))
        }
    })
}

/// A path that does not exist yet (`-o` onto an existing file is an error, derived names get a number).
fn target(o: &AudioOut, input: &Path, suffix: &str) -> Result<PathBuf> {
    let ext = out_ext(o, input)?;
    let p = base_target(o, input, suffix, &ext)?;
    match &o.out {
        Some(_) if p.exists() => {
            Err(UsageError(format!("{} already exists; choose another name or remove it", p.display())).into())
        }
        Some(_) => Ok(p),
        None => Ok(unique_path(&p)),
    }
}

fn size(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

/// Remove a half-written output after a failure and turn user mistakes into usage errors.
fn finish<T>(r: Result<T>, out: &Path) -> Result<T> {
    if r.is_err() {
        let _ = std::fs::remove_file(out);
    }
    r.map_err(classify)
}

fn done(what: &str, out: &Path) {
    eprintln!("{} {}", ui::green(what), human_size(size(out)));
    println!("{}", out.display());
}

/// Shared shape of the single-file edits.
fn simple(
    file: &Path,
    o: &AudioOut,
    suffix: &str,
    what: &str,
    cancel: &CancelToken,
    f: impl FnOnce(&Path, &Path, &Ctx) -> refract_core::Result<()>,
) -> Result<()> {
    check_input(file)?;
    let out = target(o, file, suffix)?;
    let r = with_ctx(cancel, |ctx| f(file, &out, ctx));
    finish(r, &out)?;
    done(what, &out);
    Ok(())
}

fn report_line(r: &LoudnessReport) -> String {
    format!(
        "{:.1} LUFS -> {:.1} LUFS (target {:.0}; true peak {:.1} -> {:.1} dBTP)",
        r.input_lufs, r.output_lufs, r.target_lufs, r.input_true_peak, r.output_true_peak
    )
}

fn normalize(a: &crate::cli::AudioNormalizeArgs, cancel: &CancelToken) -> Result<()> {
    check_input(&a.file)?;
    let o = NormalizeOptions {
        target: usage(LoudnessTarget::parse(&a.target))?,
        true_peak: a.true_peak,
        ..Default::default()
    };
    let out = target(&a.out, &a.file, suffix::NORMALIZED)?;
    let r = with_ctx(cancel, |ctx| at::normalize(&a.file, &out, &o, ctx));
    let report = finish(r, &out)?;
    eprintln!("{} {}, {}", ui::green("normalized"), report_line(&report), human_size(size(&out)));
    println!("{}", out.display());
    Ok(())
}

fn trim(a: &crate::cli::AudioTrimArgs, cancel: &CancelToken) -> Result<()> {
    let o = TrimOptions { start: a.start.clone(), end: a.end.clone() };
    usage(at::parse_time_range(a.start.as_deref(), a.end.as_deref()))?;
    simple(&a.file, &a.out, suffix::TRIMMED, "trimmed", cancel, |i, out, ctx| at::trim(i, out, &o, ctx))
}

fn fade(a: &crate::cli::AudioFadeArgs, cancel: &CancelToken) -> Result<()> {
    let o = FadeOptions { fade_in: a.fade_in, fade_out: a.fade_out };
    simple(&a.file, &a.out, suffix::FADED, "faded", cancel, |i, out, ctx| at::fade(i, out, &o, ctx))
}

fn silence(a: &crate::cli::AudioSilenceArgs, cancel: &CancelToken) -> Result<()> {
    let o = SilenceOptions { threshold_db: a.threshold, min_duration: a.min, edges_only: a.edges_only };
    simple(&a.file, &a.out, suffix::NOSILENCE, "removed silence", cancel, |i, out, ctx| {
        at::remove_silence(i, out, &o, ctx)
    })
}

fn volume(a: &crate::cli::AudioVolumeArgs, cancel: &CancelToken) -> Result<()> {
    simple(&a.file, &a.out, suffix::VOLUME, "changed volume", cancel, |i, out, ctx| {
        at::change_volume(i, out, a.db, ctx)
    })
}

fn speed(a: &crate::cli::AudioSpeedArgs, cancel: &CancelToken) -> Result<()> {
    let label = format!("{}-{}x", suffix::SPEED, a.factor);
    simple(&a.file, &a.out, &label, "changed speed", cancel, |i, out, ctx| at::change_speed(i, out, a.factor, ctx))
}

fn pitch(a: &crate::cli::AudioPitchArgs, cancel: &CancelToken) -> Result<()> {
    simple(&a.file, &a.out, suffix::PITCH, "shifted pitch", cancel, |i, out, ctx| {
        at::shift_pitch(i, out, a.semitones, ctx)
    })
}

fn channels(a: &crate::cli::AudioChannelArgs, n: u32, cancel: &CancelToken) -> Result<()> {
    let o = ConvertOptions { channels: Some(n), sample_rate: a.rate };
    let (suf, what) =
        if n == 1 { (suffix::MONO, "converted to mono") } else { (suffix::STEREO, "converted to stereo") };
    simple(&a.file, &a.out, suf, what, cancel, |i, out, ctx| at::convert_audio(i, out, &o, ctx))
}

fn join(a: &crate::cli::AudioJoinArgs, cancel: &CancelToken) -> Result<()> {
    for f in &a.files {
        check_input(f)?;
    }
    let out = target(&a.out, &a.files[0], suffix::JOINED)?;
    let r = with_ctx(cancel, |ctx| at::join(&a.files, &out, ctx));
    finish(r, &out)?;
    eprintln!("{} {} files, {}", ui::green("joined"), a.files.len(), human_size(size(&out)));
    println!("{}", out.display());
    Ok(())
}

fn split(a: &crate::cli::AudioSplitArgs, cancel: &CancelToken) -> Result<()> {
    check_input(&a.file)?;
    let every = usage(at::parse_span(&a.every))?;
    let ext = out_ext(&a.out, &a.file)?;
    // `-o` names the stem (its extension is the format); otherwise `<name>-part-01`.
    let base = base_target(&a.out, &a.file, "", &ext)?;
    let dir = base
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let stem = base.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "audio".into());
    let stem = at::split_stem(&dir, &stem, &ext);
    let r = with_ctx(cancel, |ctx| at::split(&a.file, &dir, &stem, &ext, every, ctx));
    let parts = match r {
        Ok(p) => p,
        Err(e) => {
            // Remove any parts written before the failure.
            let prefix = format!("{stem}-part-");
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for f in rd.flatten().filter(|f| f.file_name().to_string_lossy().starts_with(&prefix)) {
                    let _ = std::fs::remove_file(f.path());
                }
            }
            return Err(classify(e));
        }
    };
    let bytes: u64 = parts.iter().map(|p| size(p)).sum();
    eprintln!("{} {} parts, {}", ui::green("split into"), parts.len(), human_size(bytes));
    for p in &parts {
        println!("{}", p.strip_prefix(".").unwrap_or(p).display());
    }
    Ok(())
}
