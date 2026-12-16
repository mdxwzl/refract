//! Same-format compression with a single strength slider (0 = light, 100 = strong) plus per-type
//! advanced options (every setting is a kebab-case option key; see [`settings::specs`]).
//!
//! * images (jpg, png, webp, avif): re-encode at a lower quality; PNG optimised losslessly or palette-quantised.
//! * GIF: gifsicle (lossy LZW, colours, frame optimisation) with an FFmpeg fallback.
//! * PDF: Ghostscript (`pdfwrite` presets plus an image DPI override).
//! * video (mp4, mov, mkv, webm) and audio (mp3, m4a, ogg, opus, wav, flac): FFmpeg re-encode.

mod audio;
mod gif;
mod image_c;
mod pdf;
mod settings;
mod video;

pub use settings::{defaults, effective, specs};

use refract_core::{CancelToken, Ctx, Error, OptionSpec, Options, Result};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// What kind of compression applies to a format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image,
    Gif,
    Video,
    Audio,
    Pdf,
}

/// The compression kind for a canonical format id, if that format can be compressed.
pub fn kind_of(id: &str) -> Option<Kind> {
    Some(match id {
        "jpg" | "png" | "webp" | "avif" => Kind::Image,
        "gif" => Kind::Gif,
        "pdf" => Kind::Pdf,
        "mp4" | "mov" | "mkv" | "webm" => Kind::Video,
        "mp3" | "m4a" | "ogg" | "opus" | "wav" | "flac" => Kind::Audio,
        _ => return None,
    })
}

#[derive(Debug, Clone, Default)]
pub struct Params {
    /// 0..=100
    pub level: u8,
    /// Explicit option values (advanced controls); everything else follows the level.
    pub opts: BTreeMap<String, String>,
}

impl Params {
    fn user(&self) -> Options {
        Options(self.opts.clone())
    }
    fn effective(&self, id: &str) -> Options {
        effective(id, self.level.min(100), &self.user())
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Estimate {
    pub bytes: u64,
    pub detail: String,
}

/// What the controls should show for a format at a level.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub detail: String,
    pub specs: Vec<OptionSpec>,
    /// Effective value of every option (slider defaults overlaid with the user's overrides).
    pub values: BTreeMap<String, String>,
    /// Format of the produced file (JPEGs can become WebP/AVIF).
    pub output_format: String,
}

fn video_codecs() -> Vec<&'static str> {
    ["libx264", "libx265", "libsvtav1", "libvpx-vp9"].into_iter().filter(|c| refract_external::has_encoder(c)).collect()
}

pub fn plan(id: &str, p: &Params) -> Plan {
    let o = p.effective(id);
    let codecs = if kind_of(id) == Some(Kind::Video) { video_codecs() } else { Vec::new() };
    Plan {
        detail: describe(id, &o),
        specs: specs(id, &codecs),
        values: o.0.clone(),
        output_format: output_format(id, &o),
    }
}

fn describe(id: &str, o: &Options) -> String {
    if o.str("mode") == Some("size") && matches!(kind_of(id), Some(Kind::Image | Kind::Gif | Kind::Pdf)) {
        return format!("Fit under {} MB", o.str("target-size").filter(|s| !s.trim().is_empty()).unwrap_or("?"));
    }
    match kind_of(id) {
        Some(Kind::Image) => image_c::describe(id, o),
        Some(Kind::Gif) => gif::describe(o),
        Some(Kind::Video) => video::describe(o),
        Some(Kind::Audio) => audio::describe(id, o),
        Some(Kind::Pdf) => pdf::describe(o),
        None => String::new(),
    }
}

/// Format of the compressed file for `id` given the effective options.
pub fn output_format(id: &str, o: &Options) -> String {
    match kind_of(id) {
        Some(Kind::Image) => image_c::output_format(id, o),
        _ => id.to_string(),
    }
}

/// Where the compressed copy of `input` goes by default: `<name>-compressed.<ext>`.
pub fn default_output(input: &Path, dir: Option<&Path>, ext: Option<&str>) -> PathBuf {
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let ext = ext
        .map(String::from)
        .or_else(|| input.extension().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let name = if ext.is_empty() { format!("{stem}-compressed") } else { format!("{stem}-compressed.{ext}") };
    dir.map(Path::to_path_buf).or_else(|| input.parent().map(Path::to_path_buf)).unwrap_or_default().join(name)
}

/// Size target in bytes when `mode=size` (`target-size` is decimal MB, as for video); `None` in quality mode.
pub(crate) fn target_bytes(o: &Options) -> Result<Option<u64>> {
    if o.str("mode") != Some("size") {
        return Ok(None);
    }
    let mb: f64 = o
        .str("target-size")
        .and_then(|s| s.trim().parse().ok())
        .filter(|v: &f64| v.is_finite() && *v > 0.0)
        .ok_or_else(|| Error::other("enter a target size in MB"))?;
    Ok(Some((mb * 1_000_000.0) as u64))
}

/// Compress `input` (format `id`) into `output`.
pub fn compress(input: &Path, output: &Path, id: &str, p: &Params, ctx: &Ctx) -> Result<()> {
    compress_noted(input, output, id, p, ctx).map(|_| ())
}

/// Like [`compress`]; the note is set when a size target could not be reached (the smallest result is written).
pub fn compress_noted(input: &Path, output: &Path, id: &str, p: &Params, ctx: &Ctx) -> Result<Option<String>> {
    let kind = kind_of(id).ok_or_else(|| Error::Unsupported(format!("cannot compress {id} files")))?;
    let o = p.effective(id);
    if let Some(dir) = output.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let r = match kind {
        Kind::Image => image_c::compress(input, output, id, &o, ctx.scratch),
        Kind::Gif => match target_bytes(&o) {
            Ok(Some(t)) => gif::compress_fit(input, output, &o, t, ctx),
            Ok(None) => gif::compress(input, output, &o, ctx).map(|_| None),
            Err(e) => Err(e),
        },
        Kind::Video => video::compress(input, output, id, &o, None, None, ctx).map(|_| None),
        Kind::Audio => audio::compress(input, output, id, &o, ctx).map(|_| None),
        Kind::Pdf => match target_bytes(&o) {
            Ok(Some(t)) => pdf::compress_fit(input, output, &o, t, ctx),
            Ok(None) => pdf::compress(input, output, &o, ctx),
            Err(e) => Err(e),
        },
    };
    let note = match r {
        Ok(n) => n,
        Err(e) => {
            let _ = std::fs::remove_file(output);
            return Err(e);
        }
    };
    ctx.progress(1.0);
    match std::fs::metadata(output) {
        Ok(m) if m.len() > 0 => Ok(note),
        _ => Err(Error::other("compression produced no output")),
    }
}

/// Estimate the compressed size: images are encoded (downscaled when large), GIFs are optimised for
/// real, video is encoded on a short sample and extrapolated, audio is encoded.
pub fn estimate(input: &Path, id: &str, p: &Params, cancel: &CancelToken) -> Result<Estimate> {
    let kind = kind_of(id).ok_or_else(|| Error::Unsupported(format!("cannot compress {id} files")))?;
    let o = p.effective(id);
    let scratch = scratch_dir()?;
    let noop = |_f: f32| {};
    let ctx = Ctx::new(&noop, cancel, &scratch);
    let out = scratch.join("estimate.out");
    let bytes = (|| -> Result<u64> {
        match kind {
            Kind::Image => image_c::estimate(input, &out, id, &o),
            Kind::Gif => gif::estimate(input, &out, &o, &ctx),
            Kind::Video => video::estimate(input, &out, id, &o, &ctx),
            Kind::Audio => {
                audio::compress(input, &out, id, &o, &ctx)?;
                file_len(&out)
            }
            Kind::Pdf => {
                match target_bytes(&o)? {
                    Some(t) => pdf::compress_fit(input, &out, &o, t, &ctx)?,
                    None => pdf::compress(input, &out, &o, &ctx)?,
                };
                file_len(&out)
            }
        }
    })();
    let _ = std::fs::remove_dir_all(&scratch);
    Ok(Estimate { bytes: bytes?, detail: describe(id, &o) })
}

pub(crate) fn file_len(p: &Path) -> Result<u64> {
    Ok(std::fs::metadata(p)?.len())
}

fn scratch_dir() -> Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let d =
        std::env::temp_dir().join(format!("refract-est-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&d)?;
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_output_names() {
        let p = Path::new("C:/x/photo.jpg");
        assert_eq!(default_output(p, None, None), PathBuf::from("C:/x/photo-compressed.jpg"));
        assert_eq!(default_output(p, None, Some("webp")), PathBuf::from("C:/x/photo-compressed.webp"));
        assert_eq!(default_output(p, Some(Path::new("D:/o")), None), PathBuf::from("D:/o/photo-compressed.jpg"));
    }

    #[test]
    fn plan_reports_values_and_output_format() {
        let mut p = Params { level: 50, ..Default::default() };
        p.opts.insert("convert-to".into(), "avif".into());
        p.opts.insert("quality".into(), "40".into());
        let plan = plan("jpg", &p);
        assert_eq!(plan.output_format, "avif");
        assert_eq!(plan.values.get("quality").map(String::as_str), Some("40"));
        assert!(plan.specs.iter().any(|s| s.key == "progressive"));
        assert!(kind_of("wav").is_some() && kind_of("pdf") == Some(Kind::Pdf) && kind_of("docx").is_none());
    }
}
