//! Files handed over by macOS ("Open With", drops on the Dock icon). They arrive as an event instead of command line
//! arguments, and when that starts the app they are there before the page is.

use std::sync::{Mutex, PoisonError};

/// Files waiting for the page; `None` once it has picked them up and listens for `open-files` itself.
static WAITING: Mutex<Option<Vec<String>>> = Mutex::new(Some(Vec::new()));

/// The page is ready: everything that was opened before, and from now on events.
pub fn take() -> Vec<String> {
    WAITING.lock().unwrap_or_else(PoisonError::into_inner).take().unwrap_or_default()
}

/// Queue the files, or pass them to the page and show the window.
#[cfg(target_os = "macos")]
pub fn files(app: &tauri::AppHandle, files: Vec<String>) {
    use tauri::Emitter;
    if files.is_empty() {
        return;
    }
    if let Some(waiting) = WAITING.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        waiting.extend(files);
        return;
    }
    let _ = app.emit("open-files", files);
    crate::tray::show(app);
}
