//! `refract download <URL>`: fetch a video/audio with yt-dlp, optionally convert it afterwards.

use anyhow::Result;
use indicatif::{ProgressBar, ProgressDrawTarget, ProgressStyle};
use refract_core::tools;
use refract_core::{CancelToken, ConvertRequest, Engine, Error, Options, default_output, format};
use refract_external::download::{self, DownloadEvent, DownloadKind, DownloadRequest};
use refract_external::whisper;
use std::path::{Path, PathBuf};

use crate::UsageError;
use crate::cli::DownloadArgs;
use crate::ui;

/// Returns the process exit code (0 ok, 1 failed, 3 tool missing, 130 cancelled).
pub fn run(engine: &Engine, args: &DownloadArgs, cancel: &CancelToken) -> Result<i32> {
    let mut to = match args.to.as_deref() {
        Some(s) => Some(format::get(s).ok_or_else(|| {
            UsageError(format!("unknown format '{s}' (run `refract formats` to list known formats)"))
        })?),
        None => None,
    };
    let mut options = Options::default();
    if args.whisper {
        let model = args.whisper_model.as_deref().unwrap_or(whisper::DEFAULT_MODEL);
        if !whisper::MODELS.iter().any(|(n, _)| *n == model) {
            let names: Vec<_> = whisper::MODELS.iter().map(|(n, _)| *n).collect();
            return Err(UsageError(format!("unknown Whisper model '{model}' (one of: {})", names.join(", "))).into());
        }
        if tools::find("whisper").is_none() || !whisper::model_installed(model) {
            eprintln!(
                "{} Whisper model '{model}' is not installed. Run `refract tools install whisper --model {model}`.",
                ui::err_label()
            );
            return Ok(3);
        }
        options.set("model", model);
        if let Some(l) = &args.whisper_language {
            options.set("language", l.trim());
        }
        to = format::get("srt");
    }
    if let Some(l) = &args.sub_langs {
        download::sub_langs_arg(l).map_err(|e| UsageError(e.to_string()))?;
    }
    let dir = match &args.out {
        Some(d) => d.clone(),
        None => std::env::current_dir()?,
    };
    let req = DownloadRequest {
        url: args.url.clone(),
        kind: if args.audio { DownloadKind::Audio } else { DownloadKind::Video },
        quality: args.quality.clone(),
        output_dir: dir,
        start: args.start.clone(),
        end: args.end.clone(),
        playlist: args.playlist,
        subtitles: args.subs || args.sub_langs.is_some(),
        sub_langs: args.sub_langs.clone(),
    };

    let bar = if args.quiet { ProgressBar::hidden() } else { bar_for("downloading") };
    let b2 = bar.clone();
    let mut files: Vec<PathBuf> = Vec::new();
    let res = download::download_with_events(
        &req,
        cancel,
        &mut |f| b2.set_position((f.clamp(0.0, 1.0) * 1000.0) as u64),
        &mut |ev| match ev {
            DownloadEvent::File(p) => files.push(p),
            DownloadEvent::Item { index, total } => {
                if !args.quiet {
                    bar.println(format!("item {index} of {total}"));
                }
            }
        },
    );
    bar.finish_and_clear();

    let path = match res {
        Ok(p) => p,
        Err(e) => return Ok(report_failure(&e)),
    };
    if files.is_empty() {
        files.push(path);
    }
    let mut failed = false;
    for path in files {
        match postprocess(engine, args, to, &options, &path, cancel) {
            Ok(p) => println!("{}", p.display()),
            Err(130) => return Ok(130),
            Err(code) => {
                println!("{}", path.display());
                failed = true;
                if code == 3 {
                    return Ok(3);
                }
            }
        }
    }
    Ok(i32::from(failed))
}

/// Convert (or run Whisper on) one downloaded file. `Err` carries the exit code after reporting.
fn postprocess(
    engine: &Engine,
    args: &DownloadArgs,
    to: Option<&'static refract_core::Format>,
    options: &Options,
    path: &Path,
    cancel: &CancelToken,
) -> std::result::Result<PathBuf, i32> {
    let mut final_path = path.to_path_buf();
    if args.whisper && !args.quiet {
        eprintln!("saved {}", path.display());
    }
    if let Some(to) = to {
        let same =
            path.extension().and_then(|e| e.to_str()).is_some_and(|e| format::get(e).map(|f| f.id) == Some(to.id));
        if !same {
            let output = default_output(path, to, None);
            let creq = ConvertRequest {
                input: path.to_path_buf(),
                output,
                from: None,
                to: to.id,
                options: options.clone(),
                overwrite: false,
            };
            let cbar = if args.quiet {
                ProgressBar::hidden()
            } else {
                bar_for(if args.whisper { "transcribing" } else { "converting" })
            };
            let c2 = cbar.clone();
            let r = engine.convert(&creq, &move |f| c2.set_position((f.clamp(0.0, 1.0) * 1000.0) as u64), cancel);
            cbar.finish_and_clear();
            match r {
                Ok(rep) => {
                    if let Some(o) = rep.outputs.first() {
                        final_path = o.clone();
                    }
                }
                Err(e) => {
                    eprintln!("{} downloaded {}, but converting failed: {e}", ui::err_label(), path.display());
                    return Err(report_failure(&e));
                }
            }
        }
    }
    Ok(final_path)
}

fn bar_for(msg: &'static str) -> ProgressBar {
    let b = ProgressBar::with_draw_target(Some(1000), ProgressDrawTarget::stderr_with_hz(15));
    b.set_style(
        ProgressStyle::with_template("{spinner:.cyan} {msg:<12.dim} [{bar:30.green/white}] {percent:>3}%")
            .unwrap_or_else(|_| ProgressStyle::default_bar())
            .progress_chars("=> "),
    );
    b.set_message(msg);
    b.enable_steady_tick(std::time::Duration::from_millis(120));
    b
}

fn report_failure(e: &Error) -> i32 {
    match e {
        Error::Cancelled => 130,
        Error::ToolMissing { .. } => {
            eprintln!("{} {e}", ui::err_label());
            3
        }
        Error::Tool { message, .. } if message.contains("is not installed") => {
            eprintln!("{} {e}", ui::err_label());
            3
        }
        _ => {
            eprintln!("{} {e}", ui::err_label());
            1
        }
    }
}
