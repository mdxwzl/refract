//! Light image editing: crop, rotate, flip, resize and AI background removal.
//!
//! Every function works on a decoded [`DynamicImage`] (EXIF orientation already applied by [`open`]), so edits
//! can be chained. [`apply`] runs a whole [`Edits`] set in a fixed order: flip/rotate, crop, resize, background.

use crate::imgio;
use image::imageops::{self, FilterType};
use image::{DynamicImage, GrayImage, Luma, Rgba, RgbaImage};
use refract_core::{Error, Options, Result, tools};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tract_onnx::prelude::*;

/// A pixel rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    /// Parse `x,y,w,h`.
    pub fn parse(s: &str) -> Result<Self> {
        let n: std::result::Result<Vec<u32>, _> = s.split(',').map(|p| p.trim().parse::<u32>()).collect();
        match n.as_deref() {
            Ok([x, y, w, h]) => Ok(Self { x: *x, y: *y, w: *w, h: *h }),
            _ => Err(Error::other(format!("expected x,y,w,h (four whole numbers), got '{s}'"))),
        }
    }
}

/// How to resize.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ResizeSpec {
    /// Exact width, height follows the aspect ratio.
    Width(u32),
    /// Exact height, width follows the aspect ratio.
    Height(u32),
    /// Both sides scaled by this percentage.
    Percent(f64),
    /// Scale to fit inside a box, never distorting; may upscale.
    Fit(u32, u32),
    /// Exactly this size (may distort).
    Exact(u32, u32),
}

/// Options for [`remove_background`].
#[derive(Debug, Clone, Copy, Default)]
pub struct BgOptions {
    /// Fill the removed area with this colour instead of making it transparent.
    pub color: Option<[u8; 3]>,
    /// Edge softening in pixels (blur sigma applied to the mask); 0 = off.
    pub feather: f32,
}

/// A set of edits applied in a fixed order by [`apply`].
#[derive(Debug, Clone, Default)]
pub struct Edits {
    /// Mirror left-right (before rotating).
    pub flip_h: bool,
    /// Mirror top-bottom (before rotating).
    pub flip_v: bool,
    /// Clockwise degrees: 0, 90, 180 or 270.
    pub rotate: u16,
    /// Crop rectangle in the pixel space of the flipped / rotated image.
    pub crop: Option<Rect>,
    pub resize: Option<ResizeSpec>,
    pub remove_bg: Option<BgOptions>,
}

impl Edits {
    pub fn is_empty(&self) -> bool {
        !self.flip_h
            && !self.flip_v
            && self.rotate.is_multiple_of(360)
            && self.crop.is_none()
            && self.resize.is_none()
            && self.remove_bg.is_none()
    }
}

/// Decode an image file (format detected from its content), applying EXIF orientation.
pub fn open(path: &Path) -> Result<DynamicImage> {
    let fmt = refract_core::detect::detect(path)?;
    imgio::load(path, fmt.id)
}

/// Write `img` to `out`; the format follows the extension. JPEG is saved at quality 92.
pub fn save(img: DynamicImage, out: &Path) -> Result<()> {
    let ext = out.extension().map_or_default(|e| e.to_string_lossy().to_ascii_lowercase());
    let fmt =
        refract_core::format::get(&ext).ok_or_else(|| Error::Unsupported(format!("unknown extension '.{ext}'")))?;
    imgio::save(img, fmt.id, out, &Options::new().with("quality", "92"))
}

/// `<stem><suffix>.<ext>` in `dir` (default: next to `input`), made unique so nothing is overwritten.
pub fn derived_output(input: &Path, suffix: &str, ext: &str, dir: Option<&Path>) -> PathBuf {
    let stem = input.file_stem().map_or_else(|| "image".into(), |s| s.to_string_lossy().into_owned());
    let dir = dir.map(Path::to_path_buf).or_else(|| input.parent().map(Path::to_path_buf)).unwrap_or_default();
    refract_core::unique_path(&dir.join(format!("{stem}{suffix}.{ext}")))
}

/// Cut out a rectangle. It must lie fully inside the image.
pub fn crop_rect(img: &DynamicImage, r: Rect) -> Result<DynamicImage> {
    if r.w == 0 || r.h == 0 {
        return Err(Error::other("the crop area is empty"));
    }
    let (w, h) = (img.width(), img.height());
    if r.x.checked_add(r.w).is_none_or(|e| e > w) || r.y.checked_add(r.h).is_none_or(|e| e > h) {
        return Err(Error::other(format!("crop {},{} {}x{} is outside the {w}x{h} image", r.x, r.y, r.w, r.h)));
    }
    Ok(img.crop_imm(r.x, r.y, r.w, r.h))
}

/// The largest centered rectangle with the aspect `aw:ah` inside a `w`x`h` image.
pub fn aspect_rect(w: u32, h: u32, aw: u32, ah: u32) -> Result<Rect> {
    if aw == 0 || ah == 0 || w == 0 || h == 0 {
        return Err(Error::other("aspect ratio parts must be above zero"));
    }
    // Compare w/h with aw/ah using integers.
    let (cw, ch) = if (w as u64) * (ah as u64) > (h as u64) * (aw as u64) {
        // image is wider than the target: full height
        ((((h as u64) * (aw as u64)) / ah as u64).max(1) as u32, h)
    } else {
        (w, (((w as u64) * (ah as u64)) / aw as u64).max(1) as u32)
    };
    let (cw, ch) = (cw.min(w), ch.min(h));
    Ok(Rect { x: (w - cw) / 2, y: (h - ch) / 2, w: cw, h: ch })
}

/// Parse `16:9`, `4x3` or `1.5` into a pair of integers.
pub fn parse_aspect(s: &str) -> Result<(u32, u32)> {
    let s = s.trim();
    if let Some((a, b)) = s.split_once([':', 'x', '/']) {
        match (a.trim().parse::<u32>(), b.trim().parse::<u32>()) {
            (Ok(a), Ok(b)) if a > 0 && b > 0 => return Ok((a, b)),
            _ => {}
        }
    } else if let Ok(f) = s.parse::<f64>()
        && f > 0.0
        && f < 1000.0
    {
        return Ok(((f * 1000.0).round() as u32, 1000));
    }
    Err(Error::other(format!("bad aspect ratio '{s}' (try 16:9, 4:3, 1:1 or 1.5)")))
}

/// Centered crop to an aspect ratio.
pub fn crop_aspect(img: &DynamicImage, aw: u32, ah: u32) -> Result<DynamicImage> {
    crop_rect(img, aspect_rect(img.width(), img.height(), aw, ah)?)
}

/// Rotate clockwise by 90, 180 or 270 degrees (0 and 360 return a copy).
pub fn rotate(img: &DynamicImage, degrees: u16) -> Result<DynamicImage> {
    Ok(match degrees % 360 {
        0 => img.clone(),
        90 => img.rotate90(),
        180 => img.rotate180(),
        270 => img.rotate270(),
        other => return Err(Error::other(format!("can only rotate by 90, 180 or 270 degrees, not {other}"))),
    })
}

/// Mirror left-right (`horizontal`) or top-bottom.
pub fn flip(img: &DynamicImage, horizontal: bool) -> DynamicImage {
    if horizontal { img.fliph() } else { img.flipv() }
}

/// The size [`resize`] produces for a `w`x`h` source.
pub fn resize_dims(w: u32, h: u32, spec: ResizeSpec) -> Result<(u32, u32)> {
    if w == 0 || h == 0 {
        return Err(Error::other("image has no pixels"));
    }
    let scale = |v: u32, num: f64, den: f64| ((v as f64 * num / den).round() as u32).max(1);
    let (nw, nh) = match spec {
        ResizeSpec::Width(nw) if nw > 0 => (nw, scale(h, nw as f64, w as f64)),
        ResizeSpec::Height(nh) if nh > 0 => (scale(w, nh as f64, h as f64), nh),
        ResizeSpec::Percent(p) if p > 0.0 => (scale(w, p, 100.0), scale(h, p, 100.0)),
        ResizeSpec::Fit(bw, bh) if bw > 0 && bh > 0 => {
            let f = (bw as f64 / w as f64).min(bh as f64 / h as f64);
            (scale(w, f, 1.0).min(bw), scale(h, f, 1.0).min(bh))
        }
        ResizeSpec::Exact(nw, nh) if nw > 0 && nh > 0 => (nw, nh),
        _ => return Err(Error::other("the new size must be above zero")),
    };
    if nw > 32_000 || nh > 32_000 {
        return Err(Error::other(format!("{nw}x{nh} is too large")));
    }
    Ok((nw, nh))
}

/// Resize with a Lanczos3 filter.
pub fn resize(img: &DynamicImage, spec: ResizeSpec) -> Result<DynamicImage> {
    let (w, h) = resize_dims(img.width(), img.height(), spec)?;
    if (w, h) == (img.width(), img.height()) {
        return Ok(img.clone());
    }
    Ok(img.resize_exact(w, h, FilterType::Lanczos3))
}

// ---------------------------------------------------------------------------------------------------------------
// Background removal (u2netp via tract)

const MODEL_SIDE: u32 = 320;
type Model = TypedRunnableModel;

fn model_cache() -> &'static Mutex<Option<Arc<Model>>> {
    static C: std::sync::OnceLock<Mutex<Option<Arc<Model>>>> = std::sync::OnceLock::new();
    C.get_or_init(Default::default)
}

fn load_model() -> Result<Arc<Model>> {
    let mut slot = model_cache().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(m) = slot.as_ref() {
        return Ok(m.clone());
    }
    let path = tools::find("bg-model").ok_or_else(|| Error::ToolMissing {
        from: "image".into(),
        to: "image".into(),
        tool: "Background removal model".into(),
        hint: tools::install_hint("bg-model"),
    })?;
    let model = tract_onnx::onnx()
        .model_for_path(&path)
        .and_then(|m| m.with_input_fact(0, f32::fact([1usize, 3, MODEL_SIDE as usize, MODEL_SIDE as usize]).into()))
        .and_then(tract_onnx::prelude::InferenceModelExt::into_optimized)
        .and_then(tract_onnx::prelude::IntoRunnable::into_runnable)
        .map_err(|e| Error::other(format!("could not load the background model: {e}")))?;
    *slot = Some(model.clone());
    Ok(model)
}

/// Run the segmentation model: the foreground mask as the model sees it, 320 × 320 whatever the picture's size
/// (0 = background). Keep it to cut out the same picture again without running the model ([`apply_mask`]).
pub fn model_mask(img: &DynamicImage) -> Result<GrayImage> {
    let model = load_model()?;
    // A quick shrink first: Lanczos straight from a large photo is slow, and the model only sees 320 px anyway.
    let shrunk;
    let src = if img.width().max(img.height()) > 1280 {
        shrunk = img.thumbnail(1280, 1280);
        &shrunk
    } else {
        img
    };
    let rgb = src.resize_exact(MODEL_SIDE, MODEL_SIDE, FilterType::Lanczos3).to_rgb8();
    let max = rgb.as_raw().iter().copied().max().unwrap_or(255).max(1) as f32;
    const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
    const STD: [f32; 3] = [0.229, 0.224, 0.225];
    let side = MODEL_SIDE as usize;
    let input = tract_ndarray::Array4::from_shape_fn((1, 3, side, side), |(_, c, y, x)| {
        (rgb.get_pixel(x as u32, y as u32)[c] as f32 / max - MEAN[c]) / STD[c]
    });
    let out = model
        .run(tvec!(Tensor::from(input).into()))
        .map_err(|e| Error::other(format!("background model failed: {e}")))?;
    let pred =
        out[0].to_plain_array_view::<f32>().map_err(|e| Error::other(format!("unexpected model output: {e}")))?;
    let vals: Vec<f32> = pred.iter().copied().collect();
    if vals.len() != side * side {
        return Err(Error::other(format!("unexpected model output size {}", vals.len())));
    }
    let (lo, hi) = vals.iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
    let span = (hi - lo).max(1e-6);
    Ok(GrayImage::from_fn(MODEL_SIDE, MODEL_SIDE, |x, y| {
        Luma([(((vals[y as usize * side + x as usize] - lo) / span) * 255.0).round().clamp(0.0, 255.0) as u8])
    }))
}

/// Cut out `img` with a mask from [`model_mask`] (of this picture, at any size): transparent or filled with a colour.
/// The feather is applied at the mask's 320 px scale, so it costs the same for a thumbnail and a 50 MP photo.
pub fn apply_mask(img: &DynamicImage, mask: &GrayImage, opts: &BgOptions) -> DynamicImage {
    let (w, h) = (img.width().max(1), img.height().max(1));
    let mut small = mask.clone();
    if opts.feather > 0.0 {
        let sigma = (opts.feather * (mask.width() + mask.height()) as f32 / (w + h) as f32).min(50.0);
        if sigma > 0.05 {
            small = imageops::blur(&small, sigma);
        }
    }
    let mask = imageops::resize(&small, w, h, FilterType::CatmullRom);
    let mut rgba: RgbaImage = img.to_rgba8();
    for (p, m) in rgba.pixels_mut().zip(mask.pixels()) {
        let a = (p[3] as u32 * m[0] as u32 + 127) / 255;
        *p = match opts.color {
            Some(c) => {
                let blend = |fg: u8, bg: u8| ((fg as u32 * a + bg as u32 * (255 - a) + 127) / 255) as u8;
                Rgba([blend(p[0], c[0]), blend(p[1], c[1]), blend(p[2], c[2]), 255])
            }
            None => Rgba([p[0], p[1], p[2], a as u8]),
        };
    }
    DynamicImage::ImageRgba8(rgba)
}

/// Remove the background: transparent (PNG/WebP) or filled with a colour.
pub fn remove_background(img: &DynamicImage, opts: &BgOptions) -> Result<DynamicImage> {
    Ok(apply_mask(img, &model_mask(img)?, opts))
}

/// Fast background removal for on-screen previews: shrinks the image to at most `max_side` pixels on its long edge
/// first (the model only sees 320 px anyway), then removes the background. The model session is cached, so repeated
/// calls only pay for inference.
pub fn remove_background_preview(img: &DynamicImage, opts: &BgOptions, max_side: u32) -> Result<DynamicImage> {
    let max_side = max_side.max(16);
    if img.width().max(img.height()) > max_side {
        let small = img.thumbnail(max_side, max_side);
        // The feather is in pixels of the full image; scale it with the preview.
        let k = small.width() as f32 / img.width().max(1) as f32;
        remove_background(&small, &BgOptions { feather: opts.feather * k.max(0.05), ..*opts })
    } else {
        remove_background(img, opts)
    }
}

/// Parse `#rgb`, `#rrggbb` (with or without `#`) or a few names (`white`, `black`).
pub fn parse_color(s: &str) -> Result<[u8; 3]> {
    let t = s.trim().trim_start_matches('#').to_ascii_lowercase();
    match t.as_str() {
        "white" => return Ok([255, 255, 255]),
        "black" => return Ok([0, 0, 0]),
        _ => {}
    }
    let hex = match t.len() {
        3 => t.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => t,
        _ => return Err(Error::other(format!("bad colour '{s}' (use #rrggbb)"))),
    };
    let v = u32::from_str_radix(&hex, 16).map_err(|_| Error::other(format!("bad colour '{s}' (use #rrggbb)")))?;
    Ok([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// Apply a whole edit set in order: background removal (on the whole picture, so a later crop keeps the same cut-out
/// the user saw), flip, rotate, crop, resize.
pub fn apply(img: DynamicImage, e: &Edits) -> Result<DynamicImage> {
    apply_with_mask(img, e, None)
}

/// [`apply`], cutting the background out with a mask from [`model_mask`] of this picture when one is at hand
/// (the preview already ran the model, so saving does not have to).
pub fn apply_with_mask(img: DynamicImage, e: &Edits, mask: Option<&GrayImage>) -> Result<DynamicImage> {
    let mut img = img;
    if let Some(b) = &e.remove_bg {
        img = match mask {
            Some(m) => apply_mask(&img, m, b),
            None => remove_background(&img, b)?,
        };
    }
    if e.flip_h {
        img = img.fliph();
    }
    if e.flip_v {
        img = img.flipv();
    }
    if !e.rotate.is_multiple_of(360) {
        img = rotate(&img, e.rotate)?;
    }
    if let Some(r) = e.crop {
        img = crop_rect(&img, r)?;
    }
    if let Some(s) = e.resize {
        img = resize(&img, s)?;
    }
    Ok(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(w: u32, h: u32) -> DynamicImage {
        DynamicImage::ImageRgba8(RgbaImage::from_fn(w, h, |x, y| Rgba([(x % 256) as u8, (y % 256) as u8, 0, 255])))
    }

    #[test]
    fn crop_rect_bounds() {
        let i = img(100, 50);
        let c = crop_rect(&i, Rect { x: 10, y: 5, w: 30, h: 20 }).unwrap();
        assert_eq!((c.width(), c.height()), (30, 20));
        assert_eq!(c.to_rgba8().get_pixel(0, 0)[0], 10);
        assert!(crop_rect(&i, Rect { x: 90, y: 0, w: 20, h: 10 }).is_err());
        assert!(crop_rect(&i, Rect { x: 0, y: 0, w: 0, h: 10 }).is_err());
        assert!(crop_rect(&i, Rect { x: u32::MAX, y: 0, w: 2, h: 2 }).is_err());
    }

    #[test]
    fn aspect_crops_are_centered_and_maximal() {
        assert_eq!(aspect_rect(1000, 500, 1, 1).unwrap(), Rect { x: 250, y: 0, w: 500, h: 500 });
        assert_eq!(aspect_rect(500, 1000, 1, 1).unwrap(), Rect { x: 0, y: 250, w: 500, h: 500 });
        assert_eq!(aspect_rect(1920, 1080, 16, 9).unwrap(), Rect { x: 0, y: 0, w: 1920, h: 1080 });
        assert_eq!(aspect_rect(1000, 1000, 16, 9).unwrap(), Rect { x: 0, y: 219, w: 1000, h: 562 });
        assert_eq!(aspect_rect(1000, 1000, 9, 16).unwrap(), Rect { x: 219, y: 0, w: 562, h: 1000 });
        assert_eq!(aspect_rect(300, 200, 3, 2).unwrap(), Rect { x: 0, y: 0, w: 300, h: 200 });
        let c = crop_aspect(&img(400, 300), 4, 3).unwrap();
        assert_eq!((c.width(), c.height()), (400, 300));
        assert!(aspect_rect(10, 10, 0, 1).is_err());
    }

    #[test]
    fn parse_helpers() {
        assert_eq!(parse_aspect("16:9").unwrap(), (16, 9));
        assert_eq!(parse_aspect("4x3").unwrap(), (4, 3));
        assert_eq!(parse_aspect("1.5").unwrap(), (1500, 1000));
        assert!(parse_aspect("0:3").is_err());
        assert_eq!(Rect::parse("1,2,3,4").unwrap(), Rect { x: 1, y: 2, w: 3, h: 4 });
        assert!(Rect::parse("1,2,3").is_err());
        assert_eq!(parse_color("#ff8000").unwrap(), [255, 128, 0]);
        assert_eq!(parse_color("fff").unwrap(), [255, 255, 255]);
        assert!(parse_color("#12").is_err());
    }

    #[test]
    fn rotate_and_flip() {
        let i = img(40, 20);
        assert_eq!(rotate(&i, 90).unwrap().dimensions_pair(), (20, 40));
        assert_eq!(rotate(&i, 180).unwrap().dimensions_pair(), (40, 20));
        assert_eq!(rotate(&i, 270).unwrap().dimensions_pair(), (20, 40));
        assert!(rotate(&i, 45).is_err());
        // clockwise: the top-left pixel ends up top-right
        let r = rotate(&i, 90).unwrap().to_rgba8();
        assert_eq!(r.get_pixel(19, 0).0, i.to_rgba8().get_pixel(0, 0).0);
        let f = flip(&i, true).to_rgba8();
        assert_eq!(f.get_pixel(39, 0).0, i.to_rgba8().get_pixel(0, 0).0);
        let f = flip(&i, false).to_rgba8();
        assert_eq!(f.get_pixel(0, 19).0, i.to_rgba8().get_pixel(0, 0).0);
    }

    #[test]
    fn resize_sizes() {
        assert_eq!(resize_dims(1000, 500, ResizeSpec::Width(200)).unwrap(), (200, 100));
        assert_eq!(resize_dims(1000, 500, ResizeSpec::Height(100)).unwrap(), (200, 100));
        assert_eq!(resize_dims(1000, 500, ResizeSpec::Percent(50.0)).unwrap(), (500, 250));
        assert_eq!(resize_dims(1000, 500, ResizeSpec::Percent(0.01)).unwrap(), (1, 1));
        assert_eq!(resize_dims(4000, 3000, ResizeSpec::Fit(1920, 1080)).unwrap(), (1440, 1080));
        assert_eq!(resize_dims(100, 100, ResizeSpec::Fit(400, 200)).unwrap(), (200, 200));
        assert_eq!(resize_dims(100, 100, ResizeSpec::Exact(30, 40)).unwrap(), (30, 40));
        assert!(resize_dims(100, 100, ResizeSpec::Width(0)).is_err());
        assert_eq!(resize(&img(100, 50), ResizeSpec::Width(50)).unwrap().dimensions_pair(), (50, 25));
    }

    #[test]
    fn apply_runs_in_order() {
        let e = Edits {
            rotate: 90,
            crop: Some(Rect { x: 0, y: 0, w: 10, h: 20 }),
            resize: Some(ResizeSpec::Percent(50.0)),
            ..Default::default()
        };
        // 40x20 -> rotated 20x40 -> cropped 10x20 -> halved 5x10
        assert_eq!(apply(img(40, 20), &e).unwrap().dimensions_pair(), (5, 10));
        assert!(Edits::default().is_empty());
    }

    #[test]
    fn preview_without_model_downscales_or_errors_cleanly() {
        // Without the model installed this must be an error, never a panic; with it, the size is capped.
        if let Ok(i) = remove_background_preview(&img(1200, 800), &BgOptions::default(), 640) {
            assert_eq!(i.width().max(i.height()), 640);
        }
    }

    #[test]
    fn save_and_derive_names() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.png");
        save(img(8, 8), &src).unwrap();
        let out = derived_output(&src, "-cropped", "png", None);
        assert_eq!(out.file_name().unwrap(), "a-cropped.png");
        let back = open(&src).unwrap();
        assert_eq!(back.dimensions_pair(), (8, 8));
        save(back, &out).unwrap();
        assert_eq!(derived_output(&src, "-cropped", "png", None).file_name().unwrap(), "a-cropped (1).png");
    }

    trait Dims {
        fn dimensions_pair(&self) -> (u32, u32);
    }
    impl Dims for DynamicImage {
        fn dimensions_pair(&self) -> (u32, u32) {
            (self.width(), self.height())
        }
    }

    /// Needs the model: `refract tools install bg-model`, then `cargo test -p refract-native-media -- --ignored`.
    #[test]
    #[ignore]
    fn remove_background_with_real_model() {
        // a red disc on a blue-green gradient
        let src = DynamicImage::ImageRgba8(RgbaImage::from_fn(400, 300, |x, y| {
            let (dx, dy) = (x as f32 - 200.0, y as f32 - 150.0);
            if dx * dx + dy * dy < 90.0 * 90.0 { Rgba([220, 30, 30, 255]) } else { Rgba([20, (x / 3) as u8, 160, 255]) }
        }));
        let out = remove_background(&src, &BgOptions { color: None, feather: 1.0 }).unwrap().to_rgba8();
        assert_eq!((out.width(), out.height()), (400, 300));
        let centre = out.get_pixel(200, 150)[3];
        let corner = out.get_pixel(5, 5)[3];
        assert!(centre > 200 && corner < 60, "centre alpha {centre}, corner alpha {corner}");
    }

    /// Needs the model. Prints the preview time (cold, then warm) for a 1200x800 image.
    #[test]
    #[ignore]
    fn bg_preview_timing() {
        let src = img(1200, 800);
        let o = BgOptions { color: None, feather: 2.0 };
        for label in ["cold", "warm", "warm"] {
            let t = std::time::Instant::now();
            let out = remove_background_preview(&src, &o, 640).unwrap();
            println!("bg preview {label}: {:?} -> {}x{}", t.elapsed(), out.width(), out.height());
        }
    }
}
