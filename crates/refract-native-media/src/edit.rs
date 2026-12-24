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

/// A brush stroke that corrects the cut-out by hand, in pixels of the picture as [`open`] returns it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stroke {
    /// Take away what is under the brush; otherwise bring it back.
    pub erase: bool,
    /// Only what belongs together with the picture under the brush's centre line; whatever sticks out of the brush
    /// and is separated from it by an edge stays as it is.
    pub smart: bool,
    pub radius: f32,
    pub points: Vec<[f32; 2]>,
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
    let mask = imageops::resize(&feathered(mask, opts.feather, (w, h)), w, h, FilterType::CatmullRom);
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

/// Soften a mask of a `w`x`h` picture; the feather is in pixels of that picture.
fn feathered(mask: &GrayImage, feather: f32, (w, h): (u32, u32)) -> GrayImage {
    let sigma = (feather * (mask.width() + mask.height()) as f32 / (w + h).max(1) as f32).min(50.0);
    if sigma > 0.05 { imageops::blur(mask, sigma) } else { mask.clone() }
}

/// Longest side of the mask while it is corrected by hand.
const TOUCH_SIDE: u32 = 1536;

/// A cut-out corrected with brush strokes. The mask has a fixed size that depends on the picture only, so the preview
/// and the saved file show the same edges. More strokes can be added at any time.
#[derive(Clone)]
pub struct TouchUp {
    mask: GrayImage,
    /// slightly blurred copy at the size of the mask, for finding edges
    pic: Arc<RgbaImage>,
    /// mask size / picture size
    k: f32,
}

impl TouchUp {
    /// Start from a mask of [`model_mask`]; the feather is applied before the strokes, which stay crisp.
    pub fn new(img: &DynamicImage, mask: &GrayImage, feather: f32) -> Self {
        let small = if img.width().max(img.height()) > TOUCH_SIDE {
            img.thumbnail(TOUCH_SIDE, TOUCH_SIDE).to_rgba8()
        } else {
            img.to_rgba8()
        };
        let (w, h) = small.dimensions();
        Self {
            mask: imageops::resize(
                &feathered(mask, feather, (img.width(), img.height())),
                w,
                h,
                FilterType::CatmullRom,
            ),
            pic: Arc::new(imageops::blur(&small, 0.8)),
            k: w as f32 / img.width().max(1) as f32,
        }
    }

    /// The corrected mask, for [`apply_mask`] without a feather.
    pub fn mask(&self) -> &GrayImage {
        &self.mask
    }

    /// Paint one stroke: a round brush with a slightly soft edge, dragged along the points. Going over the same spot
    /// twice changes nothing more, so slow and fast strokes look the same.
    pub fn paint(&mut self, s: &Stroke) {
        let Some(area) = BrushArea::new(s, self.k, self.mask.dimensions()) else { return };
        let part = s.smart.then(|| self.same_object(&area, s.erase));
        for y in 0..area.h {
            for x in 0..area.w {
                let i = y * area.w + x;
                let mut cover = area.cover(i);
                if let Some(p) = &part {
                    cover *= p[i];
                }
                if cover > 0.0 {
                    let v = &mut self.mask.get_pixel_mut((area.x0 + x) as u32, (area.y0 + y) as u32)[0];
                    let full = (cover * 255.0).round() as u8;
                    *v = if s.erase { (*v).min(255 - full) } else { (*v).max(full) };
                }
            }
        }
    }

    /// Which pixels under the brush (0..1) go with what its centre line touches. Two regions grow over the picture:
    /// one from the centre line, one from the pixels just outside the brush that must stay as they are. A pixel closer
    /// in colour to where the second one started lies on the other side of an edge.
    fn same_object(&self, area: &BrushArea, erase: bool) -> Vec<f32> {
        // a colour difference that is no edge yet
        const SAME: u32 = 12 * COST_UNIT;
        let colour = |i: usize| self.pic.get_pixel((area.x0 + i % area.w) as u32, (area.y0 + i / area.w) as u32).0;
        let stays = |i: usize| {
            let m = self.mask.get_pixel((area.x0 + i % area.w) as u32, (area.y0 + i / area.w) as u32)[0];
            colour(i)[3] > 127 && (m > 127) == erase
        };
        let cells = 0..area.w * area.h;
        let core: Vec<usize> = cells.clone().filter(|&i| area.dist[i] <= (area.r * 0.3).max(0.75)).collect();
        let ring: Vec<usize> = cells
            .clone()
            .filter(|&i| area.dist[i] > area.reach && area.dist[i] <= area.reach + 2.5 && stays(i))
            .collect();
        if core.is_empty() || ring.is_empty() {
            return vec![1.0; area.w * area.h];
        }
        let from_core = area.grow(&core, &colour);
        let from_ring = area.grow(&ring, &colour);
        let goes: Vec<bool> = cells.map(|i| from_core[i] <= SAME || from_core[i] <= from_ring[i]).collect();
        // The soft rim of the object is neither its colour nor the other side's: what would stay as a hairline goes too.
        let solid: Vec<bool> = goes.iter().enumerate().map(|(i, &g)| !g && stays(i)).collect();
        let part: Vec<f32> = area.opened(&solid).iter().map(|&keep| if keep { 0.0 } else { 1.0 }).collect();
        area.smooth(&part)
    }
}

/// Fixed-point scale of the way costs in [`BrushArea::grow`].
const COST_UNIT: u32 = 16;

/// The part of the mask a stroke can touch, with the distance of every pixel to the brush's centre line.
struct BrushArea {
    x0: usize,
    y0: usize,
    w: usize,
    h: usize,
    r: f32,
    soft: f32,
    /// distance at which the brush ends completely
    reach: f32,
    dist: Vec<f32>,
}

impl BrushArea {
    fn new(s: &Stroke, k: f32, (mw, mh): (u32, u32)) -> Option<Self> {
        let r = s.radius * k;
        if !r.is_finite() || r <= 0.0 {
            return None;
        }
        let r = r.max(0.5);
        let soft = (r * 0.12).clamp(1.0, 12.0);
        let reach = r + soft / 2.0;
        let pts: Vec<[f32; 2]> =
            s.points.iter().map(|p| [p[0] * k, p[1] * k]).filter(|p| p[0].is_finite() && p[1].is_finite()).collect();
        let first = *pts.first()?;
        let (mut lo, mut hi) = (first, first);
        for p in &pts {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
        // the ring around the brush belongs to the area; the casts clamp to 0
        let pad = reach + 3.0;
        let (x0, y0) = ((lo[0] - pad).floor() as usize, (lo[1] - pad).floor() as usize);
        let x1 = ((hi[0] + pad).ceil() as usize).min(mw as usize);
        let y1 = ((hi[1] + pad).ceil() as usize).min(mh as usize);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let (w, h) = (x1 - x0, y1 - y0);
        let mut dist = vec![f32::MAX; w * h];
        for i in 0..pts.len() {
            if i == 0 && pts.len() > 1 {
                continue;
            }
            let (a, b) = (pts[i.saturating_sub(1)], pts[i]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len2 = dx * dx + dy * dy;
            let near = |v: f32, o: usize, n: usize| (v.max(0.0) as usize).saturating_sub(o).min(n);
            for y in near(a[1].min(b[1]) - pad, y0, h)..near(a[1].max(b[1]) + pad + 1.0, y0, h) {
                for x in near(a[0].min(b[0]) - pad, x0, w)..near(a[0].max(b[0]) + pad + 1.0, x0, w) {
                    let (px, py) = ((x0 + x) as f32 + 0.5 - a[0], (y0 + y) as f32 + 0.5 - a[1]);
                    let t = if len2 > 0.0 { ((px * dx + py * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
                    let d = &mut dist[y * w + x];
                    *d = d.min((px - t * dx).hypot(py - t * dy));
                }
            }
        }
        Some(Self { x0, y0, w, h, r, soft, reach, dist })
    }

    /// How much of the brush lies on a pixel, 0..1.
    fn cover(&self, i: usize) -> f32 {
        ((self.reach - self.dist[i]) / self.soft).clamp(0.0, 1.0)
    }

    fn neighbours(&self, i: usize) -> impl Iterator<Item = usize> + use<> {
        let (w, h) = (self.w, self.h);
        let (x, y) = (i % w, i / w);
        (y.saturating_sub(1)..(y + 2).min(h))
            .flat_map(move |ny| (x.saturating_sub(1)..(x + 2).min(w)).map(move |nx| ny * w + nx))
            .filter(move |&n| n != i)
    }

    /// Reach every pixel under the brush from `seeds`. The cost is the largest colour difference on the way to the seed
    /// it started from (not to the pixel before: soft edges would let it slip across in small steps), plus a little
    /// for the distance.
    fn grow(&self, seeds: &[usize], colour: &impl Fn(usize) -> [u8; 4]) -> Vec<u32> {
        use std::cmp::Reverse;
        let mut cost = vec![u32::MAX; self.w * self.h];
        let mut start = vec![[0u8; 4]; self.w * self.h];
        let mut open = std::collections::BinaryHeap::new();
        for &i in seeds {
            cost[i] = 0;
            start[i] = colour(i);
            open.push(Reverse((0u32, i)));
        }
        while let Some(Reverse((c, i))) = open.pop() {
            if c > cost[i] {
                continue;
            }
            let a = start[i];
            for n in self.neighbours(i) {
                if self.dist[n] > self.reach + 2.5 {
                    continue;
                }
                let b = colour(n);
                let d = (0..3).map(|k| (a[k] as f32 - b[k] as f32).powi(2)).sum::<f32>().sqrt();
                let next = c.max((d * COST_UNIT as f32) as u32) + 1;
                if next < cost[n] {
                    cost[n] = next;
                    start[n] = a;
                    open.push(Reverse((next, n)));
                }
            }
        }
        cost
    }

    /// Drop everything thinner than 5 pixels (erode, then grow back). The border of the area does not count as thin.
    fn opened(&self, v: &[bool]) -> Vec<bool> {
        let erode = |v: &[bool]| (0..v.len()).map(|i| v[i] && self.neighbours(i).all(|n| v[n])).collect::<Vec<_>>();
        let grow = |v: &[bool]| (0..v.len()).map(|i| v[i] || self.neighbours(i).any(|n| v[n])).collect::<Vec<_>>();
        grow(&grow(&erode(&erode(v))))
    }

    /// 3x3 average, so the edge found does not look like stairs.
    fn smooth(&self, v: &[f32]) -> Vec<f32> {
        (0..v.len())
            .map(|i| {
                let (sum, n) = self.neighbours(i).fold((v[i], 1.0), |(s, n), j| (s + v[j], n + 1.0));
                sum / n
            })
            .collect()
    }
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

    fn alpha_at(t: &TouchUp, x: u32, y: u32) -> u8 {
        t.mask().get_pixel(x, y)[0]
    }

    #[test]
    fn strokes_erase_and_restore() {
        let i = img(100, 60);
        let full = GrayImage::from_pixel(32, 32, Luma([255]));
        let erase = Stroke { erase: true, smart: false, radius: 8.0, points: vec![[20.0, 30.0], [80.0, 30.0]] };
        let mut t = TouchUp::new(&i, &full, 0.0);
        t.paint(&erase);
        t.paint(&Stroke { erase: false, smart: false, radius: 5.0, points: vec![[50.0, 30.0]] });
        assert_eq!(alpha_at(&t, 30, 30), 0, "erased along the line");
        assert_eq!(alpha_at(&t, 50, 30), 255, "brought back");
        assert_eq!(alpha_at(&t, 30, 50), 255, "outside the brush");
        // applied before rotating
        let e = Edits { rotate: 90, remove_bg: Some(BgOptions::default()), ..Default::default() };
        let out = apply_with_mask(i.clone(), &e, Some(t.mask())).unwrap().to_rgba8();
        assert_eq!((out.width(), out.height()), (60, 100));
        assert_eq!(out.get_pixel(29, 30)[3], 0);
        // off the picture, empty or broken strokes are harmless
        for smart in [false, true] {
            t.paint(&Stroke {
                erase: true,
                smart,
                radius: 5.0,
                points: vec![[-900.0, -900.0], [f32::NAN, 1.0], [9e9, 9e9]],
            });
            t.paint(&Stroke { erase: true, smart, radius: f32::INFINITY, points: vec![[1.0, 1.0]] });
            t.paint(&Stroke { erase: true, smart, radius: 5.0, points: vec![[-50.0, -50.0]] });
            t.paint(&Stroke { erase: true, smart, radius: 5.0, points: vec![] });
        }
    }

    #[test]
    fn smart_strokes_stop_at_edges() {
        // a dark shirt on the left, an orange pan on the right, some noise on both; the edge is at x = 100
        let i = DynamicImage::ImageRgba8(RgbaImage::from_fn(200, 100, |x, y| {
            let n = ((x * 7 + y * 13) % 5) as u8;
            if x < 100 { Rgba([30 + n, 30, 36 + n, 255]) } else { Rgba([200 - n, 130 + n, 60, 255]) }
        }));
        let full = GrayImage::from_pixel(32, 32, Luma([255]));
        // the brush covers x 85..125 and with it a good bit of shirt
        let stroke = |erase, smart| Stroke { erase, smart, radius: 20.0, points: vec![[108.0, 30.0], [108.0, 70.0]] };
        let mut t = TouchUp::new(&i, &full, 0.0);
        t.paint(&stroke(true, true));
        assert_eq!(alpha_at(&t, 95, 50), 255, "the shirt stays");
        assert_eq!(alpha_at(&t, 104, 50), 0, "the pan goes up to the edge");
        assert_eq!(alpha_at(&t, 122, 50), 0, "and as far as the brush reaches");
        assert_eq!(alpha_at(&t, 140, 50), 255);
        let mut plain = TouchUp::new(&i, &full, 0.0);
        plain.paint(&stroke(true, false));
        assert_eq!(alpha_at(&plain, 95, 50), 0, "without edges everything under the brush goes");
        // a dark pan in front of a dark shirt: a faint edge counts too
        let dark = DynamicImage::ImageRgba8(RgbaImage::from_fn(200, 100, |x, _| {
            if x < 100 { Rgba([30, 30, 36, 255]) } else { Rgba([60, 55, 50, 255]) }
        }));
        let mut t = TouchUp::new(&dark, &full, 0.0);
        t.paint(&stroke(true, true));
        assert_eq!((alpha_at(&t, 95, 50), alpha_at(&t, 122, 50)), (255, 0));
        // bringing back works the same way round
        let mut t = TouchUp::new(&i, &GrayImage::from_pixel(32, 32, Luma([0])), 0.0);
        t.paint(&stroke(false, true));
        assert_eq!((alpha_at(&t, 95, 50), alpha_at(&t, 108, 50)), (0, 255));
    }

    #[test]
    fn smart_strokes_do_not_leak_along_soft_edges() {
        // a dark pan (an ellipse with a soft rim) in front of a dark shirt; where the rim runs flat, its colour changes
        // in tiny steps from pan to shirt
        let i = DynamicImage::ImageRgba8(RgbaImage::from_fn(400, 200, |x, y| {
            let d = ((x as f32 - 250.0) / 150.0).hypot((y as f32 - 100.0) / 50.0);
            let pan = ((1.0 - d) * 30.0 + 0.5).clamp(0.0, 1.0);
            let mix = |a: f32, b: f32| (a + (b - a) * pan).round() as u8;
            Rgba([mix(30.0, 60.0), mix(30.0, 55.0), mix(36.0, 50.0), 255])
        }));
        let mut t = TouchUp::new(&i, &GrayImage::from_pixel(32, 32, Luma([255])), 0.0);
        t.paint(&Stroke { erase: true, smart: true, radius: 80.0, points: vec![[200.0, 100.0], [300.0, 100.0]] });
        assert_eq!(alpha_at(&t, 250, 100), 0);
        assert_eq!(alpha_at(&t, 200, 135), 0, "the pan up to its rim");
        assert_eq!(alpha_at(&t, 200, 160), 255, "the shirt below it");
        assert_eq!(alpha_at(&t, 250, 170), 255);
        // the same pan with nothing behind it: no hairline is left along the rim
        let inside =
            |x: u32, y: u32, r: f32| ((x as f32 - 250.0) / (150.0 + r)).hypot((y as f32 - 100.0) / (50.0 + r)) < 1.0;
        let i = DynamicImage::ImageRgba8(RgbaImage::from_fn(400, 200, |x, y| {
            if inside(x, y, 0.0) { Rgba([60, 55, 50, 255]) } else { Rgba([120, 160, 185, 255]) }
        }));
        let cut = GrayImage::from_fn(400, 200, |x, y| Luma([if inside(x, y, 2.0) { 255 } else { 0 }]));
        let mut t = TouchUp::new(&i, &cut, 0.0);
        t.paint(&Stroke { erase: true, smart: true, radius: 80.0, points: vec![[200.0, 100.0], [300.0, 100.0]] });
        assert!((160..340).all(|x| (30..170).all(|y| alpha_at(&t, x, y) < 8)));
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
