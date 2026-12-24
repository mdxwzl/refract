//! Install a newer Refract from inside the app (Windows): download the installer of the latest release, check its
//! signature against the public key in `tauri.conf.json` and run it. It closes this app and starts the new one.

use tauri::AppHandle;

/// Can this build update itself? Debug builds would replace the installed app, so they only do it for a test server.
pub fn available() -> bool {
    cfg!(windows) && (cfg!(not(debug_assertions)) || test_endpoint().is_some())
}

/// Debug builds can take the update from somewhere else, to try the whole way without a release.
fn test_endpoint() -> Option<String> {
    if cfg!(debug_assertions) { std::env::var("REFRACT_UPDATE_URL").ok() } else { None }
}

/// Download and start the newest installer. Sends `update-progress` (0..1) and only returns when it failed.
#[cfg(windows)]
#[tauri::command]
pub async fn install_app_update(app: AppHandle) -> Result<(), String> {
    use tauri::Emitter;
    use tauri_plugin_updater::UpdaterExt;

    if !available() {
        return Err("This build cannot update itself".into());
    }
    let mut builder = app.updater_builder();
    if let Some(url) = test_endpoint() {
        let url = url.parse().map_err(|e| format!("REFRACT_UPDATE_URL: {e}"))?;
        builder = builder.endpoints(vec![url]).map_err(|e| e.to_string())?;
    }
    let update = builder
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())?
        .ok_or("There is no newer version")?;
    let (mut got, mut shown) = (0u64, 0u64);
    update
        .download_and_install(
            |chunk, total| {
                got += chunk as u64;
                let percent = total.filter(|t| *t > 0).map_or(0, |t| got * 100 / t);
                if percent != shown {
                    shown = percent;
                    let _ = app.emit("update-progress", percent as f64 / 100.0);
                }
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())
}

#[cfg(not(windows))]
#[tauri::command]
pub async fn install_app_update(_app: AppHandle) -> Result<(), String> {
    Err("Refract can only update itself on Windows".into())
}
