//! Window placement: a small fixed-width window anchored to one of nine spots of the work area.

use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

/// The window is created hidden and shown by the first fit, so it never flashes at the wrong size.
/// Later fits leave visibility alone: a window hidden to the tray stays hidden.
static SHOWN: AtomicBool = AtomicBool::new(false);

/// Logical width of the window.
const WIDTH: f64 = 440.0;
/// Smallest logical height.
const MIN_HEIGHT: f64 = 140.0;
/// Logical gap between the window and the work-area edge.
const MARGIN: f64 = 16.0;
/// Share of the work-area height the window may use.
const MAX_SHARE: f64 = 0.75;

/// Resizes the window to `WIDTH` x `height` (logical px, clamped) and anchors it to `corner` (one of nine spots) of the current
/// monitor's work area. Shows the window on the first call. Returns the maximum logical height, so the UI can scroll
/// its list instead of growing past it.
#[tauri::command]
pub fn fit_window(window: WebviewWindow, height: f64, corner: Option<String>) -> Result<f64, String> {
    let monitor = window
        .current_monitor()
        .map_err(|e| e.to_string())?
        .or(window.primary_monitor().map_err(|e| e.to_string())?)
        .ok_or("no monitor found")?;
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let (ax, ay) = (area.position.x as f64, area.position.y as f64);
    let (aw, ah) = (area.size.width as f64, area.size.height as f64);

    let max_h = (ah / scale * MAX_SHARE).floor().max(MIN_HEIGHT);
    let h = if height.is_finite() { height } else { MIN_HEIGHT }.clamp(MIN_HEIGHT, max_h).round();

    let (pw, ph) = ((WIDTH * scale).round(), (h * scale).round());
    let m = (MARGIN * scale).round();
    let corner = corner.unwrap_or_default();
    // "top-left" … "bottom-right", "top-center", "middle-left", "center", … (unknown → bottom-right).
    let x = if corner.ends_with("left") {
        ax + m
    } else if corner.ends_with("center") {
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
    Ok(max_h)
}
