//! Small helpers shared by the backends.

use refract_core::{Error, Options, Result};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Run `f`, turning a panic inside a third-party decoder into an [`Error`].
pub fn guard<T>(what: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(_) => {
            Err(Error::Other(format!("{what} crashed while processing this file (corrupt or unsupported input)")))
        }
    }
}

/// Parse `#rgb`, `#rrggbb`, `rrggbb` or a few colour names. Returns RGB.
pub fn parse_color(s: &str) -> Option<[u8; 3]> {
    let t = s.trim().trim_start_matches('#').to_ascii_lowercase();
    match t.as_str() {
        "white" => return Some([255, 255, 255]),
        "black" => return Some([0, 0, 0]),
        "red" => return Some([255, 0, 0]),
        "green" => return Some([0, 128, 0]),
        "blue" => return Some([0, 0, 255]),
        "gray" | "grey" => return Some([128, 128, 128]),
        _ => {}
    }
    let hex = |i: usize, n: usize| u8::from_str_radix(t.get(i..i + n)?, 16).ok();
    match t.len() {
        3 => Some([hex(0, 1)? * 17, hex(1, 1)? * 17, hex(2, 1)? * 17]),
        6 | 8 => Some([hex(0, 2)?, hex(2, 2)?, hex(4, 2)?]),
        _ => None,
    }
}

/// The `background` option (default white). `transparent` yields `None`.
pub fn background(opts: &Options) -> Option<[u8; 3]> {
    match opts.str("background") {
        None => Some([255, 255, 255]),
        Some(s) if s.eq_ignore_ascii_case("transparent") || s.eq_ignore_ascii_case("none") => None,
        Some(s) => Some(parse_color(s).unwrap_or([255, 255, 255])),
    }
}

/// Compute output dimensions from optional `width`/`height`, keeping aspect ratio.
pub fn target_size(w: u32, h: u32, opts: &Options) -> Option<(u32, u32)> {
    let tw = opts.i64("width").filter(|v| *v > 0).map(|v| v as u32);
    let th = opts.i64("height").filter(|v| *v > 0).map(|v| v as u32);
    let (nw, nh) = match (tw, th) {
        (None, None) => return None,
        (Some(a), Some(b)) => (a, b),
        (Some(a), None) => (a, ((h as f64 * a as f64 / w as f64).round() as u32).max(1)),
        (None, Some(b)) => (((w as f64 * b as f64 / h as f64).round() as u32).max(1), b),
    };
    let (nw, nh) = (nw.clamp(1, 32768), nh.clamp(1, 32768));
    if (nw, nh) == (w, h) { None } else { Some((nw, nh)) }
}
