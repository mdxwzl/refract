//! Watch folders: report new, fully written files so the UI can convert them automatically.

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};

/// A file must be quiet this long (and keep its size) before it is reported.
const SETTLE: Duration = Duration::from_millis(1500);
/// Files refract wrote itself are ignored for this long.
const OWN_OUTPUT_TTL: Duration = Duration::from_secs(60);

const TEMP_EXTS: &[&str] = &["crdownload", "part", "tmp", "temp", "download", "partial", "opdownload", "ytdl", "swp"];

#[derive(Deserialize, Clone, Debug)]
pub struct Rule {
    folder: String,
    to: String,
    #[serde(default = "yes")]
    enabled: bool,
}
fn yes() -> bool {
    true
}

#[derive(Serialize, Clone)]
struct WatchFile {
    path: String,
    to: String,
}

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

fn own_outputs() -> &'static Mutex<Vec<(PathBuf, Instant)>> {
    static O: Mutex<Vec<(PathBuf, Instant)>> = Mutex::new(Vec::new());
    &O
}

/// Remember a file refract is about to write so the watcher does not convert it again.
pub fn note_output(path: &Path) {
    let mut v = own_outputs().lock().unwrap();
    v.retain(|(_, t)| t.elapsed() < OWN_OUTPUT_TTL);
    v.push((path.to_path_buf(), Instant::now()));
}

fn is_own_output(path: &Path) -> bool {
    let mut v = own_outputs().lock().unwrap();
    v.retain(|(_, t)| t.elapsed() < OWN_OUTPUT_TTL);
    v.iter().any(|(p, _)| p == path)
}

struct Pending {
    to: String,
    last_event: Instant,
    size: Option<u64>,
}

#[derive(Default)]
pub struct Watcher_ {
    inner: Mutex<Option<Running>>,
}
struct Running {
    _watchers: Vec<RecommendedWatcher>,
    stop: Arc<std::sync::atomic::AtomicBool>,
}
pub type WatchState<'a> = State<'a, Watcher_>;

#[tauri::command]
pub fn set_watch_rules(handle: AppHandle, state: WatchState<'_>, rules: Vec<Rule>) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    if let Some(old) = state.inner.lock().unwrap().take() {
        old.stop.store(true, Ordering::Relaxed);
    }
    let rules: Vec<Rule> = rules.into_iter().filter(|r| r.enabled && !r.to.is_empty()).collect();
    if rules.is_empty() {
        return Ok(());
    }
    let pending: Arc<Mutex<HashMap<PathBuf, Pending>>> = Default::default();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut watchers = Vec::new();
    for rule in rules {
        let dir = PathBuf::from(&rule.folder);
        if !dir.is_dir() {
            continue;
        }
        let (p2, to) = (pending.clone(), rule.to.clone());
        let mut w = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(ev) = res else { return };
            if !matches!(ev.kind, EventKind::Create(_) | EventKind::Modify(_)) {
                return;
            }
            for path in ev.paths {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if name.is_empty() || is_temp_name(&name) || !path.is_file() {
                    continue;
                }
                p2.lock().unwrap().insert(path, Pending { to: to.clone(), last_event: Instant::now(), size: None });
            }
        })
        .map_err(|e| e.to_string())?;
        w.watch(&dir, RecursiveMode::NonRecursive).map_err(|e| format!("Cannot watch {}: {e}", rule.folder))?;
        watchers.push(w);
    }
    let (flag, h) = (stop.clone(), handle.clone());
    std::thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(500));
            let mut ready = Vec::new();
            {
                let mut p = pending.lock().unwrap();
                p.retain(|path, item| {
                    if item.last_event.elapsed() < SETTLE {
                        return true;
                    }
                    let Ok(meta) = std::fs::metadata(path) else { return false };
                    // Still growing: wait another round.
                    if item.size != Some(meta.len()) {
                        item.size = Some(meta.len());
                        item.last_event = Instant::now();
                        return true;
                    }
                    if meta.len() > 0 && !is_own_output(path) {
                        ready.push((path.clone(), item.to.clone()));
                    }
                    false
                });
            }
            for (path, to) in ready {
                let _ = h.emit("watch-file", WatchFile { path: path.to_string_lossy().into_owned(), to });
            }
        }
    });
    *state.inner.lock().unwrap() = Some(Running { _watchers: watchers, stop });
    Ok(())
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

    #[test]
    fn own_outputs_are_remembered() {
        let p = PathBuf::from("C:/x/own-output.png");
        assert!(!is_own_output(&p));
        note_output(&p);
        assert!(is_own_output(&p));
        assert!(!is_own_output(Path::new("C:/x/other.png")));
    }
}
