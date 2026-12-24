//! Smaller commands: the supported-sites list, clipboard images / files, yt-dlp and app update checks.

use std::sync::Mutex;

use refract_core::{CancelToken, tools};
use refract_external::sites::{self, Site, UrlCheck};
use refract_external::update::{self, AppUpdate};
use tauri::ipc::{InvokeBody, Request};

type CmdResult<T> = Result<T, String>;

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> CmdResult<T> + Send + 'static) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
}

/// In-memory copy of the site list for the per-keystroke host matching.
static SITES: Mutex<Option<Vec<Site>>> = Mutex::new(None);

fn cached_sites() -> CmdResult<Vec<Site>> {
    if let Some(s) = SITES.lock().unwrap().as_ref() {
        return Ok(s.clone());
    }
    let s = sites::supported_sites().map_err(|e| e.to_string())?;
    *SITES.lock().unwrap() = Some(s.clone());
    Ok(s)
}

#[tauri::command]
pub async fn supported_sites() -> CmdResult<Vec<Site>> {
    blocking(cached_sites).await
}

/// Is the link supported? Host match first; otherwise asks yt-dlp (may use the network).
#[tauri::command]
pub async fn check_site_url(url: String) -> CmdResult<UrlCheck> {
    blocking(move || sites::check_url(&url, &CancelToken::new()).map_err(|e| e.to_string())).await
}

/// Offline part of the check: the site whose host matches, if any. Errors (no yt-dlp) read as "unknown".
#[tauri::command]
pub async fn match_site_host(url: String) -> CmdResult<Option<Site>> {
    blocking(move || Ok(sites::match_host(&cached_sites()?, &url).cloned())).await
}

/// Save PNG bytes (the request body) from the clipboard to `<data>/clipboard/<name>`; returns the path.
/// The file name travels in the `x-name` header.
#[tauri::command]
pub fn save_clipboard_image(request: Request<'_>) -> CmdResult<String> {
    let InvokeBody::Raw(bytes) = request.body() else { return Err("no image data".into()) };
    let name = request
        .headers()
        .get("x-name")
        .and_then(|v| v.to_str().ok())
        .map(|n| n.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect::<String>())
        .filter(|n| n.ends_with(".png") && n.len() > 4)
        .unwrap_or_else(|| "clipboard.png".to_string());
    let dir = tools::data_dir().ok_or("no data folder")?.join("clipboard");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // keep the folder from growing forever: drop pasted images older than a week
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let week = std::time::Duration::from_secs(7 * 24 * 3600);
        for e in rd.flatten() {
            let old =
                e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > week);
            if old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let path = dir.join(name);
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}

/// Files copied in Explorer or Finder, as paths. Empty when the clipboard holds none.
#[tauri::command]
pub fn clipboard_files() -> Vec<String> {
    crate::clipboard::read_files()
}

/// Update yt-dlp (`-U`, or the package manager that owns it). Resolves to a message.
#[tauri::command]
pub async fn update_ytdlp() -> CmdResult<String> {
    let r = blocking(|| update::update_ytdlp(&CancelToken::new()).map_err(|e| e.to_string())).await;
    *SITES.lock().unwrap() = None;
    r
}

/// Check GitHub for a newer Refract. `None` when up to date, when there is no release yet, or on macOS when the
/// release has no `.dmg`.
#[tauri::command]
pub async fn check_app_update() -> CmdResult<Option<AppUpdate>> {
    let found = blocking(|| update::check_app_update(env!("CARGO_PKG_VERSION")).map_err(|e| e.to_string())).await?;
    Ok(found.map(|u| AppUpdate { installable: u.installable && crate::updater::available(), ..u }))
}
