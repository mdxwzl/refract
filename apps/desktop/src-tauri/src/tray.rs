//! Tray icon, the global "open" shortcut, and hide-instead-of-close.

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

fn main_window<R: Runtime>(app: &AppHandle<R>) -> Option<WebviewWindow<R>> {
    app.get_webview_window("main")
}

/// Bring the window back (from the tray, a shortcut or a second launch).
pub fn show<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = main_window(app) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Show the window, or hide it when it is already in front.
pub fn toggle<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = main_window(app) {
        if w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false) {
            let _ = w.hide();
        } else {
            show(app);
        }
    }
}

/// Creates the tray icon: left click toggles the window, right click shows Open / Quit.
pub fn init<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open refract", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &sep, &quit])?;
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("refract")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| match e.id().as_ref() {
            "open" => show(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                let app = tray.app_handle();
                match main_window(app) {
                    Some(w) if w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false) => {
                        let _ = w.hide();
                    }
                    _ => show(app),
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Hide the window to the tray.
#[tauri::command]
pub fn hide_window(window: WebviewWindow) -> Result<(), String> {
    window.hide().map_err(|e| e.to_string())
}

/// Replaces the global "open refract" shortcut. `None` or an empty string removes it.
/// Accepts accelerators like `Ctrl+Alt+K` or `Ctrl+Shift+Space`.
#[tauri::command]
pub fn set_shortcut(app: AppHandle, accelerator: Option<String>) -> Result<(), String> {
    let gs = app.global_shortcut();
    gs.unregister_all().map_err(|e| e.to_string())?;
    let Some(acc) = accelerator.filter(|a| !a.trim().is_empty()) else { return Ok(()) };
    let shortcut: Shortcut = acc.parse().map_err(|e| format!("invalid shortcut '{acc}': {e}"))?;
    gs.on_shortcut(shortcut, |app, _, e| {
        if e.state() == ShortcutState::Pressed {
            toggle(app);
        }
    })
    .map_err(|e| format!("{acc} is already used by another program ({e})"))
}

/// Swaps the window and tray icon for the one matching an accent palette (unknown ids use aurora).
#[tauri::command]
pub async fn set_app_icon(app: AppHandle, palette: String) -> Result<(), String> {
    let bytes: &'static [u8] = match palette.as_str() {
        "sunset" => include_bytes!("../icons/palettes/sunset.png"),
        "ocean" => include_bytes!("../icons/palettes/ocean.png"),
        "ember" => include_bytes!("../icons/palettes/ember.png"),
        "synthwave" => include_bytes!("../icons/palettes/synthwave.png"),
        "lagoon" => include_bytes!("../icons/palettes/lagoon.png"),
        "rose" => include_bytes!("../icons/palettes/rose.png"),
        "glacier" => include_bytes!("../icons/palettes/glacier.png"),
        _ => include_bytes!("../icons/palettes/aurora.png"),
    };
    let icon = Image::from_bytes(bytes).map_err(|e| e.to_string())?;
    if let Some(w) = main_window(&app) {
        w.set_icon(icon.clone()).map_err(|e| e.to_string())?;
    }
    if let Some(t) = app.tray_by_id("main") {
        t.set_icon(Some(icon)).map_err(|e| e.to_string())?;
    }
    Ok(())
}
