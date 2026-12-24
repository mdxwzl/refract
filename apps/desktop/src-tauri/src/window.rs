//! Window placement and look: a resizable window anchored to one of nine spots of the work area, and the
//! translucent (Mica / Acrylic, on macOS vibrancy) background.

use std::sync::atomic::{AtomicBool, Ordering};
use tauri::utils::config::WindowEffectsConfig;
use tauri::window::{Color, Effect, EffectState, EffectsBuilder};
use tauri::{Emitter, PhysicalPosition, PhysicalSize, Theme, WebviewWindow, Window, WindowEvent};

/// The window is created hidden and shown by the first placement, so it never flashes at the wrong spot or size.
/// Later placements leave visibility alone: a window hidden to the tray stays hidden.
static SHOWN: AtomicBool = AtomicBool::new(false);

/// Set while the window is hidden (to the tray); the next focus tells the page to put it back at its spot.
static HIDDEN: AtomicBool = AtomicBool::new(false);

/// Called for every window event: when the window comes back from the tray the page gets `window-shown` and
/// re-applies the placement setting (the user may have dragged the window elsewhere before hiding it).
pub fn track(window: &Window, event: &WindowEvent) {
    match event {
        WindowEvent::CloseRequested { .. } => HIDDEN.store(true, Ordering::SeqCst),
        WindowEvent::Focused(false) if !window.is_visible().unwrap_or(true) => HIDDEN.store(true, Ordering::SeqCst),
        WindowEvent::Focused(true) if HIDDEN.swap(false, Ordering::SeqCst) => {
            let _ = window.emit("window-shown", ());
        }
        _ => {}
    }
}

/// Hide the window to the tray. The page stays loaded and keeps working (watched folders, running jobs), but gives back
/// the memory for drawing.
pub fn hide<R: tauri::Runtime>(window: &WebviewWindow<R>) -> tauri::Result<()> {
    window.hide()?;
    save_memory(window, true);
    Ok(())
}

/// Bring the window back and in front.
pub fn show<R: tauri::Runtime>(window: &WebviewWindow<R>) {
    save_memory(window, false);
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

#[cfg(windows)]
fn save_memory<R: tauri::Runtime>(window: &WebviewWindow<R>, on: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, ICoreWebView2_19,
    };
    use windows::core::Interface;
    let _ = window.with_webview(move |webview| {
        let level =
            if on { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
        let controller = webview.controller();
        // SAFETY: plain COM calls on the live controller, on the UI thread that `with_webview` runs this on.
        unsafe {
            let _ = controller.SetIsVisible(!on);
            // not there in old WebView2 versions
            if let Ok(core) = controller.CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_19>()) {
                let _ = core.SetMemoryUsageTargetLevel(level);
            }
        }
    });
}

#[cfg(not(windows))]
fn save_memory<R: tauri::Runtime>(_window: &WebviewWindow<R>, _on: bool) {}

/// Default and limits (logical px); keep in step with `tauri.conf.json` and `tauri.macos.conf.json`.
const DEFAULT_SIZE: (f64, f64) = (920.0, 700.0);
const MIN_SIZE: (f64, f64) = (480.0, 440.0);
const MAX_SIZE: (f64, f64) = (1400.0, 1000.0);
/// Logical gap between the window and the work-area edge.
const MARGIN: f64 = 16.0;

/// Places the window at `corner` (one of nine spots) of the current monitor's work area, using `width` x `height`
/// (logical px, clamped to the limits and the work area) or, when absent, the window's current size. Shows the window
/// on the first call.
#[tauri::command]
pub fn place_window(
    window: WebviewWindow,
    corner: Option<String>,
    width: Option<f64>,
    height: Option<f64>,
) -> Result<(), String> {
    let monitor = window
        .current_monitor()
        .map_err(|e| e.to_string())?
        .or(window.primary_monitor().map_err(|e| e.to_string())?)
        .ok_or("no monitor found")?;
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let (ax, ay) = (area.position.x as f64, area.position.y as f64);
    let (aw, ah) = (area.size.width as f64, area.size.height as f64);

    let current = window.outer_size().map_err(|e| e.to_string())?;
    let want = |v: Option<f64>, cur: u32, default: f64| match v {
        Some(v) if v.is_finite() => v,
        _ if cur > 0 => cur as f64 / scale,
        _ => default,
    };
    let lw = want(width, current.width, DEFAULT_SIZE.0)
        .clamp(MIN_SIZE.0, MAX_SIZE.0)
        .min((aw / scale - 2.0 * MARGIN).max(MIN_SIZE.0));
    let lh = want(height, current.height, DEFAULT_SIZE.1)
        .clamp(MIN_SIZE.1, MAX_SIZE.1)
        .min((ah / scale - 2.0 * MARGIN).max(MIN_SIZE.1));

    let (pw, ph) = ((lw * scale).round(), (lh * scale).round());
    let m = (MARGIN * scale).round();
    let corner = corner.unwrap_or_default();
    // "top-left" … "bottom-right", "top-center", "middle-left", "center", … (unknown → bottom-right).
    let x = if corner.ends_with("left") {
        ax + m
    } else if corner.ends_with("center") || corner == "center" {
        ax + (aw - pw) / 2.0
    } else {
        ax + aw - pw - m
    };
    let y = if corner.starts_with("top") {
        ay + m
    } else if corner.starts_with("middle") || corner == "center" {
        ay + (ah - ph) / 2.0
    } else {
        ay + ah - ph - m
    };

    window.set_size(PhysicalSize::new(pw as u32, ph as u32)).map_err(|e| e.to_string())?;
    window.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32)).map_err(|e| e.to_string())?;
    if !SHOWN.swap(true, Ordering::SeqCst) {
        window.show().map_err(|e| e.to_string())?;
        let _ = window.set_focus();
    }
    Ok(())
}

/// Sets the window theme (`"dark"`, `"light"` or `None` for the system's) and switches the translucent background
/// on or off. Resolves to what is active: `"mica"`, `"acrylic"`, `"vibrancy"` or `"none"`.
#[tauri::command]
pub fn set_window_look(window: WebviewWindow, translucent: bool, theme: Option<String>) -> Result<String, String> {
    let theme = match theme.as_deref() {
        Some("dark") => Some(Theme::Dark),
        Some("light") => Some(Theme::Light),
        _ => None,
    };
    let _ = window.set_theme(theme);
    if !translucent {
        window.set_effects(None::<WindowEffectsConfig>).map_err(|e| e.to_string())?;
        return Ok("none".into());
    }
    if cfg!(target_os = "macos") {
        // stays translucent in the background too, like Acrylic on Windows
        let blur = EffectsBuilder::new().effect(Effect::UnderWindowBackground).state(EffectState::Active).build();
        return window.set_effects(blur).map(|()| "vibrancy".into()).map_err(|e| e.to_string());
    }
    // Acrylic blurs what is behind the window (Mica only tints with the wallpaper, so nothing shows through).
    // No tint here: the page paints its own veil, whose strength the user sets in Settings.
    let acrylic = EffectsBuilder::new().effect(Effect::Acrylic).color(Color(0, 0, 0, 0)).build();
    if window.set_effects(acrylic).is_ok() {
        return Ok("acrylic".into());
    }
    let mica = EffectsBuilder::new().effect(Effect::Mica).build();
    match window.set_effects(mica) {
        Ok(()) => Ok("mica".into()),
        Err(e) => Err(e.to_string()),
    }
}
