//! Same-format compression with a single strength slider (0 = light, 100 = strong).
//!
//! * images (jpg, png, webp, avif): re-encode at a lower quality; PNG is optimised losslessly and
//!   palette-quantised at higher levels.
//! * GIF: gifsicle (lossy LZW, colour reduction, frame optimisation) with an FFmpeg fallback.
//! * video (mp4, mov, mkv, webm): re-encode with a higher CRF, a lower resolution cap and less audio.

mod gif;
mod image_c;
mod levels;
mod video;

pub use levels::{GifOverrides, GifSettings, VideoSettings, gif_settings, image_quality, png_colors, video_settings};

use refract_core::{CancelToken, Ctx, Error, Result};
use serde::Serialize;
use std::path::{Path, PathBuf};

/// What kind of compression applies to a format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image(&'static str),
    Gif,
    Video { webm: bool },
}

/// The compression kind for a canonical format id, if that format can be compressed.
pub fn kind_of(id: &str) -> Option<Kind> {
    Some(match id {
        "jpg" => Kind::Image("jpg"),
        "png" => Kind::Image("png"),
        "webp" => Kind::Image("webp"),
        "avif" => Kind::Image("avif"),
        "gif" => Kind::Gif,
        "mp4" | "mov" | "mkv" => Kind::Video { webm: false },
        "webm" => Kind::Video { webm: true },
        _ => return None,
    })
}

#[derive(Debug, Clone, Default)]
pub struct Params {
    /// 0..=100
    pub level: u8,
    pub gif: GifOverrides,
}

#[derive(Debug, Clone, Serialize)]
pub struct Estimate {
    pub bytes: u64,
    pub detail: String,
}

/// Where the compressed copy of `input` goes by default: `<name>-compressed.<ext>`.
pub fn default_output(input: &Path, dir: Option<&Path>) -> PathBuf {
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let ext = input.extension().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = if ext.is_empty() { format!("{stem}-compressed") } else { format!("{stem}-compressed.{ext}") };
    dir.map(Path::to_path_buf).or_else(|| input.parent().map(Path::to_path_buf)).unwrap_or_default().join(name)
}

/// Human description of what the level does for this format.
pub fn describe(id: &str, p: &Params) -> String {
    match kind_of(id) {
        Some(Kind::Image(f)) => image_c::describe(f, p.level),
        Some(Kind::Gif) => gif::describe(&gif_settings(p.level).with(&p.gif)),
        Some(Kind::Video { webm }) => video::describe(&video_settings(p.level, webm)),
        None => String::new(),
    }
}

/// Compress `input` (format `id`) into `output`.
pub fn compress(input: &Path, output: &Path, id: &str, p: &Params, ctx: &Ctx) -> Result<()> {
    let kind = kind_of(id).ok_or_else(|| Error::Unsupported(format!("cannot compress {id} files")))?;
    if let Some(dir) = output.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let r = match kind {
        Kind::Image(f) => image_c::compress(input, output, f, p.level),
        Kind::Gif => gif::compress(input, output, &gif_settings(p.level).with(&p.gif), ctx),
        Kind::Video { webm } => video::compress(input, output, &video_settings(p.level, webm), webm, None, ctx),
    };
    if r.is_err() {
        let _ = std::fs::remove_file(output);
        return r;
    }
    ctx.progress(1.0);
    match std::fs::metadata(output) {
        Ok(m) if m.len() > 0 => Ok(()),
        _ => Err(Error::other("compression produced no output")),
    }
}

/// Estimate the compressed size without producing a real output: images are encoded (downscaled
/// when large), GIFs are optimised for real, videos are encoded on a short sample and extrapolated.
pub fn estimate(input: &Path, id: &str, p: &Params, cancel: &CancelToken) -> Result<Estimate> {
    let kind = kind_of(id).ok_or_else(|| Error::Unsupported(format!("cannot compress {id} files")))?;
    let scratch = tempfile_dir()?;
    let noop = |_f: f32| {};
    let ctx = Ctx::new(&noop, cancel, &scratch);
    let out = scratch.join("estimate.out");
    let bytes = match kind {
        Kind::Image(f) => image_c::estimate(input, &out, f, p.level)?,
        Kind::Gif => {
            gif::compress(input, &out, &gif_settings(p.level).with(&p.gif), &ctx)?;
            file_len(&out)?
        }
        Kind::Video { webm } => video::estimate(input, &out, &video_settings(p.level, webm), webm, &ctx)?,
    };
    let _ = std::fs::remove_dir_all(&scratch);
    Ok(Estimate { bytes, detail: describe(id, p) })
}

pub(crate) fn file_len(p: &Path) -> Result<u64> {
    Ok(std::fs::metadata(p)?.len())
}

fn tempfile_dir() -> Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let d =
        std::env::temp_dir().join(format!("refract-est-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&d)?;
    Ok(d)
}
