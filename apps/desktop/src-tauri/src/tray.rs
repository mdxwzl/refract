//! Tray icon, the global "open" shortcut, and hide-instead-of-close.

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use std::sync::RwLock;

static LOCALE: RwLock<String> = RwLock::new(String::new());

/// `"en"` or `"de"`: what the frontend last set, else the OS language.
pub fn current_locale() -> String {
    let set = LOCALE.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
    if !set.is_empty() {
        return set;
    }
    normalize(&sys_locale::get_locale().unwrap_or_default())
}

fn normalize(l: &str) -> String {
    if l.to_ascii_lowercase().starts_with("de") { "de" } else { "en" }.to_string()
}

/// Tray strings: (open, quit).
fn labels(locale: &str) -> (&'static str, &'static str) {
    if locale == "de" { ("Refract \u{f6}ffnen", "Beenden") } else { ("Open Refract", "Quit") }
}

fn build_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let (open_l, quit_l) = labels(&current_locale());
    let open = MenuItem::with_id(app, "open", open_l, true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", quit_l, true, None::<&str>)?;
    Menu::with_items(app, &[&open, &sep, &quit])
}

/// Sets the UI language (`"en"` or `"de"`): rebuilds the tray menu and updates the Explorer entry's label.
#[tauri::command]
pub fn set_locale(app: AppHandle, locale: String) -> Result<(), String> {
    let new = normalize(&locale);
    let changed = current_locale() != new;
    *LOCALE.write().unwrap_or_else(std::sync::PoisonError::into_inner) = new;
    // the menus already use this language (e.g. the frontend repeats the OS language at startup): nothing to rewrite
    if !changed {
        return Ok(());
    }
    if let Some(t) = app.tray_by_id("main") {
        t.set_menu(Some(build_menu(&app).map_err(|e| e.to_string())?)).map_err(|e| e.to_string())?;
    }
    crate::explorer::refresh();
    Ok(())
}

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
    let menu = build_menu(app)?;
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("Refract")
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
        "onyx" => include_bytes!("../icons/palettes/onyx.png"),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_normalizes_and_labels() {
        assert_eq!(normalize("de-DE"), "de");
        assert_eq!(normalize("DE"), "de");
        assert_eq!(normalize("en-US"), "en");
        assert_eq!(normalize(""), "en");
        assert_eq!(labels("de"), ("Refract \u{f6}ffnen", "Beenden"));
        assert_eq!(labels("en"), ("Open Refract", "Quit"));
    }
}
