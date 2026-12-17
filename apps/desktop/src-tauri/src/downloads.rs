//! Download a video / audio from a URL with yt-dlp (see `refract_external::download`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use refract_core::{CancelToken, Error};
use refract_external::download::{self, DownloadKind, DownloadRequest};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

/// Cancel tokens of running downloads, by id.
#[derive(Default)]
pub struct Downloads(Mutex<HashMap<String, CancelToken>>);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UrlInfo {
    title: String,
    uploader: Option<String>,
    duration_sec: Option<f64>,
    thumbnail: Option<String>,
    playlist: Option<PlaylistInfo>,
    max_height: Option<u32>,
    max_abr: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistInfo {
    title: String,
    count: u32,
}

/// Optional download settings from the UI.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct DownloadExtra {
    start: Option<String>,
    end: Option<String>,
    playlist: bool,
    subtitles: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DownloadItemEvent {
    id: String,
    index: u32,
    total: u32,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DownloadFile {
    id: String,
    path: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DownloadProgress {
    id: String,
    progress: f64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DownloadDone {
    id: String,
    path: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DownloadError {
    id: String,
    message: String,
    cancelled: bool,
}

#[tauri::command]
pub async fn url_info(url: String) -> Result<UrlInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        download::url_info(&url, &CancelToken::new()).map_err(|e| e.to_string()).map(|i| UrlInfo {
            title: i.title,
            uploader: i.uploader,
            duration_sec: i.duration_sec,
            thumbnail: i.thumbnail,
            max_height: i.max_height,
            max_abr: i.max_abr,
            playlist: i.playlist.map(|p| PlaylistInfo { title: p.title, count: p.count }),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn download_url(
    handle: AppHandle,
    state: State<'_, Downloads>,
    id: String,
    url: String,
    kind: String,
    quality: Option<String>,
    output_dir: Option<String>,
    extra: Option<DownloadExtra>,
) -> Result<(), String> {
    let extra = extra.unwrap_or_default();
    let kind = match kind.as_str() {
        "video" => DownloadKind::Video,
        "audio" => DownloadKind::Audio,
        other => return Err(format!("unknown download kind '{other}'")),
    };
    let output_dir = match output_dir.filter(|d| !d.trim().is_empty()) {
        Some(d) => PathBuf::from(d),
        None => handle
            .path()
            .download_dir()
            .or_else(|_| handle.path().home_dir())
            .map_err(|e| format!("no download folder: {e}"))?,
    };
    let token = CancelToken::new();
    state.0.lock().unwrap().insert(id.clone(), token.clone());
    let req = DownloadRequest {
        url,
        kind,
        quality,
        output_dir,
        start: extra.start,
        end: extra.end,
        playlist: extra.playlist,
        subtitles: extra.subtitles,
        ..Default::default()
    };

    std::thread::spawn(move || {
        let mut last = -1.0f64;
        let res = download::download_with_events(
            &req,
            &token,
            &mut |p| {
                if p - last >= 0.005 || p >= 1.0 {
                    last = p;
                    let _ = handle
                        .emit("download-progress", DownloadProgress { id: id.clone(), progress: p.clamp(0.0, 1.0) });
                }
            },
            &mut |ev| match ev {
                download::DownloadEvent::Item { index, total } => {
                    let _ = handle.emit("download-item", DownloadItemEvent { id: id.clone(), index, total });
                }
                download::DownloadEvent::File(p) => {
                    let _ = handle
                        .emit("download-file", DownloadFile { id: id.clone(), path: p.to_string_lossy().into_owned() });
                }
            },
        );
        handle.state::<Downloads>().0.lock().unwrap().remove(&id);
        match res {
            Ok(path) => {
                let _ = handle.emit("download-done", DownloadDone { id, path: path.to_string_lossy().into_owned() });
            }
            Err(e) => {
                let cancelled = matches!(e, Error::Cancelled);
                let message = if cancelled { "Cancelled".to_string() } else { e.to_string() };
                let _ = handle.emit("download-error", DownloadError { id, message, cancelled });
            }
        }
    });
    Ok(())
}

#[tauri::command]
pub fn cancel_download(state: State<'_, Downloads>, id: String) {
    if let Some(t) = state.0.lock().unwrap().get(&id) {
        t.cancel();
    }
}
