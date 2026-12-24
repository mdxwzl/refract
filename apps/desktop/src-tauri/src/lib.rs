//! refract desktop: thin Tauri layer over `refract-core`.

mod audio;
mod clipboard;
mod commands;
mod downloads;
mod edit;
mod explorer;
mod extras;
mod jobs;
mod ocr;
mod opened;
mod pdf;
mod sharex;
mod tray;
mod updater;
mod video;
mod watch;
mod whats_new;
mod window;

use refract_core::Engine;
use std::sync::{Arc, RwLock};
use tauri::{Emitter, Manager, WindowEvent};

pub struct AppState {
    pub engine: SharedEngine,
    pub pool: Arc<jobs::Pool>,
}

/// The engine in use. Hold the lock only to clone the inner `Arc`: installing a tool swaps in a new engine, and
/// running conversions keep theirs.
pub type SharedEngine = Arc<RwLock<Arc<Engine>>>;

/// Look for the external tools again, after one was installed or removed.
pub fn rebuild_engine(engine: &SharedEngine) {
    refract_core::tools::clear_cache();
    let fresh = Arc::new(refract_backends::engine());
    *engine.write().unwrap() = fresh;
}

pub fn run() {
    let state = AppState {
        engine: Arc::new(RwLock::new(Arc::new(refract_backends::engine()))),
        pool: Arc::new(jobs::Pool::default()),
    };
    let builder = tauri::Builder::default();
    #[cfg(windows)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    builder
        // A second launch (Start menu, "Open with") brings the running window back and hands over its files.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            let files: Vec<String> =
                argv.into_iter().skip(1).filter(|a| !a.starts_with('-') && std::path::Path::new(a).exists()).collect();
            if !files.is_empty() {
                let _ = app.emit("open-files", files);
            }
            tray::show(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_drag::init())
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .manage(downloads::Downloads::default())
        .manage(watch::Watcher_::default())
        .setup(|app| {
            tray::init(app.handle())?;
            Ok(())
        })
        // Closing only hides to the tray; "Quit" in the tray menu exits.
        .on_window_event(|window, event| {
            window::track(window, event);
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if let Some(w) = window.app_handle().get_webview_window(window.label()) {
                    let _ = window::hide(&w);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_formats,
            commands::output_formats,
            commands::inspect_files,
            commands::targets,
            commands::common_targets,
            commands::route_options,
            commands::convert,
            commands::cancel_job,
            commands::cancel_all,
            commands::backend_status,
            commands::install_tool,
            commands::tool_disk,
            commands::tool_versions,
            commands::set_gpu,
            commands::gpu_name,
            whats_new::whats_new,
            commands::uninstall_tool,
            commands::open_path,
            commands::reveal_path,
            commands::copy_files,
            commands::paths_exist,
            commands::compress_plan,
            commands::compress_estimate,
            commands::meta_read,
            commands::meta_write,
            commands::meta_strip,
            watch::set_watch_rules,
            explorer::explorer_menu_enabled,
            explorer::set_explorer_menu,
            commands::thumbnail,
            edit::edit_preview,
            edit::edit_close,
            edit::edit_run,
            edit::edit_bg_preview,
            edit::edit_ocr,
            edit::edit_copy,
            pdf::pdf_info,
            pdf::pdf_langs,
            pdf::pdf_run,
            audio::audio_info,
            audio::audio_run,
            audio::audio_peaks,
            audio::audio_allow,
            audio::audio_preview,
            video::video_info,
            video::video_thumbs,
            video::video_run,
            video::name_example,
            commands::initial_files,
            downloads::url_info,
            downloads::download_url,
            downloads::cancel_download,
            window::place_window,
            window::set_window_look,
            tray::hide_window,
            tray::set_locale,
            tray::set_shortcut,
            tray::set_app_icon,
            sharex::sharex_available,
            sharex::sharex_upload,
            extras::supported_sites,
            extras::check_site_url,
            extras::match_site_host,
            extras::save_clipboard_image,
            extras::clipboard_files,
            extras::update_ytdlp,
            extras::check_app_update,
            updater::install_app_update,
        ])
        .build(tauri::generate_context!())
        .expect("error while running refract")
        .run(|app, event| {
            #[cfg(target_os = "macos")]
            match event {
                // a click on the Dock icon brings the hidden window back
                tauri::RunEvent::Reopen { .. } => tray::show(app),
                // "Open With" in Finder, or files dropped on the Dock icon
                tauri::RunEvent::Opened { urls } => {
                    let paths = urls.iter().filter_map(|u| u.to_file_path().ok());
                    opened::files(app, paths.map(|p| p.to_string_lossy().into_owned()).collect());
                }
                _ => {}
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        });
}
