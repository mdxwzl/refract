//! `refract watch <DIR> --to <fmt>`: convert new files as they appear, until Ctrl+C.

use anyhow::Result;
use notify::{Event, EventKind, RecursiveMode, Watcher};
use refract_core::{CancelToken, Engine, format};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::UsageError;
use crate::cli::{ConvertArgs, WatchArgs};
use crate::convert::{Status, run_convert};
use crate::presets::{self, PresetKind};
use crate::ui::{bold, dim};

/// A file must be quiet this long (and keep its size) before it is converted.
const SETTLE: Duration = Duration::from_millis(1500);

const TEMP_EXTS: &[&str] = &["crdownload", "part", "tmp", "temp", "download", "partial", "opdownload", "ytdl", "swp"];

/// True for names that are partial downloads, editor/OS temp files or hidden files.
pub fn is_temp_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with('.')
        || lower.starts_with("~$")
        || lower.ends_with('~')
        || lower == "desktop.ini"
        || lower == "thumbs.db"
    {
        return true;
    }
    Path::new(&lower).extension().and_then(|e| e.to_str()).is_some_and(|e| TEMP_EXTS.contains(&e))
}

struct Pending {
    last_event: Instant,
    size: Option<u64>,
}

/// Runs until cancelled (exit code 130 is mapped by `main`; a clean stop returns 0).
pub fn run(engine: &Engine, args: &WatchArgs, cancel: &CancelToken) -> Result<i32> {
    if !args.dir.is_dir() {
        return Err(UsageError(format!("{} is not a folder", args.dir.display())).into());
    }
    let preset_to = match &args.preset {
        Some(name) => presets::get_kind(name, PresetKind::Convert).map_err(|e| UsageError(e.to_string()))?.to,
        None => None,
    };
    let to_name = args
        .to
        .clone()
        .or(preset_to)
        .ok_or_else(|| UsageError("no target format: use --to <fmt> (or a preset that has one)".into()))?;
    let to = format::get(&to_name).ok_or_else(|| {
        UsageError(format!("unknown format '{to_name}' (run `refract formats` to list known formats)"))
    })?;

    let (tx, rx) = mpsc::channel::<PathBuf>();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        let Ok(ev) = res else { return };
        if matches!(ev.kind, EventKind::Create(_) | EventKind::Modify(_)) {
            for p in ev.paths {
                let _ = tx.send(p);
            }
        }
    })?;
    let mode = if args.recursive { RecursiveMode::Recursive } else { RecursiveMode::NonRecursive };
    watcher.watch(&args.dir, mode)?;
    println!(
        "Watching {} for new files, converting to {} {}",
        bold(args.dir.display()),
        bold(to.id),
        dim("(Ctrl+C to stop)")
    );

    let mut pending: HashMap<PathBuf, Pending> = HashMap::new();
    let mut own: HashSet<PathBuf> = HashSet::new();
    let mut counter = 0usize;
    if let Some(out) = &args.out {
        own.extend(std::fs::read_dir(out).into_iter().flatten().flatten().map(|e| e.path()));
    }
    while !cancel.is_cancelled() {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(path) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let target_ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| format::get(e).map(|f| f.id) == Some(to.id));
                if !name.is_empty() && !is_temp_name(&name) && !target_ext && path.is_file() && !own.contains(&path) {
                    pending.insert(path, Pending { last_event: Instant::now(), size: None });
                }
                while let Ok(p) = rx.try_recv() {
                    let n = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    if !n.is_empty() && !is_temp_name(&n) && p.is_file() && !own.contains(&p) {
                        pending.entry(p).or_insert(Pending { last_event: Instant::now(), size: None }).last_event =
                            Instant::now();
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        let mut ready = Vec::new();
        pending.retain(|path, item| {
            if item.last_event.elapsed() < SETTLE {
                return true;
            }
            let Ok(meta) = std::fs::metadata(path) else { return false };
            if item.size != Some(meta.len()) {
                item.size = Some(meta.len());
                item.last_event = Instant::now();
                return true;
            }
            if meta.len() > 0 {
                ready.push(path.clone());
            }
            false
        });
        for path in ready {
            if cancel.is_cancelled() {
                break;
            }
            if own.contains(&path) {
                continue;
            }
            let conv = ConvertArgs {
                inputs: vec![path.to_string_lossy().into_owned()],
                to: Some(to.id.to_string()),
                out: args.out.as_ref().map(|d| d.to_string_lossy().into_owned()),
                options: args.options.clone(),
                preset: args.preset.clone(),
                name: args.name.clone(),
                name_offset: counter,
                jobs: Some(1),
                ..Default::default()
            };
            counter += 1;
            match run_convert(engine, &conv, cancel) {
                Ok(summary) => {
                    for r in &summary.results {
                        if let Status::Done(rep) = &r.status {
                            own.extend(rep.outputs.iter().cloned());
                        }
                    }
                }
                Err(e) => eprintln!("{} {}: {e}", crate::ui::err_label(), path.display()),
            }
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_names() {
        for n in ["a.crdownload", "movie.mp4.part", "x.TMP", ".hidden", "~$doc.docx", "notes.txt~", "desktop.ini"] {
            assert!(is_temp_name(n), "{n}");
        }
        for n in ["photo.jpg", "a.part.mp4", "report.pdf"] {
            assert!(!is_temp_name(n), "{n}");
        }
    }
}
