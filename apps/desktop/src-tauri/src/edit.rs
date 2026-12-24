//! Light image editing for the Edit image view: a preview and one command that applies all pending edits.

use std::path::{Path, PathBuf};
use std::time::Instant;

use base64::Engine as _;
use image::DynamicImage;
use refract_native_media::edit::{self, BgOptions, Edits, Rect, ResizeSpec, Stroke, TouchUp};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

use tauri::State;

use crate::AppState;

type CmdResult<T> = Result<T, String>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditPreview {
    /// `data:` URL of a downscaled copy (EXIF orientation applied).
    data_url: String,
    /// Pixel size of the full image (after EXIF orientation).
    width: u32,
    height: u32,
    bytes: u64,
}

/// A downscaled copy of the image for the preview, plus its real size.
#[tauri::command]
pub async fn edit_preview(path: String) -> CmdResult<EditPreview> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = Path::new(&path);
        let bytes = std::fs::metadata(p).map_err(|e| e.to_string())?.len();
        let img = decoded(&path)?;
        let (width, height) = (img.width(), img.height());
        let small = if width > 1000 || height > 800 { img.thumbnail(1000, 800) } else { (*img).clone() };
        let mut buf = std::io::Cursor::new(Vec::new());
        let (mime, small) =
            if small.color().has_alpha() { ("png", small) } else { ("jpeg", DynamicImage::ImageRgb8(small.to_rgb8())) };
        let fmt = if mime == "png" { image::ImageFormat::Png } else { image::ImageFormat::Jpeg };
        small.write_to(&mut buf, fmt).map_err(|e| e.to_string())?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
        Ok(EditPreview { data_url: format!("data:image/{mime};base64,{b64}"), width, height, bytes })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Deserialize)]
pub struct CropRect {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum ResizeReq {
    Width { w: u32 },
    Height { h: u32 },
    Percent { percent: f64 },
    Fit { w: u32, h: u32 },
    Exact { w: u32, h: u32 },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BgReq {
    /// `#rrggbb`; absent = transparent.
    color: Option<String>,
    #[serde(default)]
    feather: f32,
    #[serde(default)]
    strokes: Vec<StrokeReq>,
}

/// A brush stroke correcting the cut-out, in pixels of the full, unrotated picture.
#[derive(Deserialize)]
pub struct StrokeReq {
    erase: bool,
    #[serde(default)]
    smart: bool,
    radius: f32,
    points: Vec<[f32; 2]>,
}

impl From<&StrokeReq> for Stroke {
    fn from(s: &StrokeReq) -> Self {
        Self { erase: s.erase, smart: s.smart, radius: s.radius, points: s.points.clone() }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditRequest {
    input: String,
    #[serde(default)]
    rotate: u16,
    #[serde(default)]
    flip_h: bool,
    #[serde(default)]
    flip_v: bool,
    crop: Option<CropRect>,
    resize: Option<ResizeReq>,
    remove_bg: Option<BgReq>,
    #[serde(default)]
    output_dir: Option<String>,
    #[serde(default)]
    overwrite: bool,
    /// Write exactly here (Save / Save as), replacing a file that is there; the format follows its extension.
    #[serde(default)]
    output: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditDone {
    output: String,
    width: u32,
    height: u32,
    bytes: u64,
    elapsed_ms: u64,
}

fn out_ext(input: &Path, bg_transparent: bool) -> String {
    if bg_transparent {
        return if input.extension().is_some_and(|e| e.eq_ignore_ascii_case("webp")) { "webp" } else { "png" }.into();
    }
    let ext = input.extension().map_or_default(|e| e.to_string_lossy().to_ascii_lowercase());
    match ext.as_str() {
        "jpeg" | "jpe" => "jpg".into(),
        "png" | "jpg" | "webp" | "gif" | "bmp" | "tiff" | "tif" | "avif" | "qoi" | "tga" => ext,
        _ => "png".into(),
    }
}

impl EditRequest {
    fn edits(&self) -> Result<Edits, String> {
        let color = match self.remove_bg.as_ref().and_then(|b| b.color.as_deref()) {
            Some(c) => Some(edit::parse_color(c).map_err(|e| e.to_string())?),
            None => None,
        };
        Ok(Edits {
            flip_h: self.flip_h,
            flip_v: self.flip_v,
            rotate: self.rotate,
            crop: self.crop.as_ref().map(|c| Rect { x: c.x, y: c.y, w: c.w, h: c.h }),
            resize: self.resize.as_ref().map(|r| match *r {
                ResizeReq::Width { w } => ResizeSpec::Width(w),
                ResizeReq::Height { h } => ResizeSpec::Height(h),
                ResizeReq::Percent { percent } => ResizeSpec::Percent(percent),
                ResizeReq::Fit { w, h } => ResizeSpec::Fit(w, h),
                ResizeReq::Exact { w, h } => ResizeSpec::Exact(w, h),
            }),
            remove_bg: self.remove_bg.as_ref().map(|b| BgOptions { color, feather: b.feather.max(0.0) }),
        })
    }
}

/// The picture with every pending edit applied.
fn render(req: &EditRequest, edits: &Edits) -> Result<DynamicImage, String> {
    let src = decoded(&req.input)?;
    let Some(bg) = &req.remove_bg else {
        return edit::apply((*src).clone(), edits).map_err(|e| e.to_string());
    };
    // the background step runs on the whole picture, as the preview did: reuse its mask
    let (mask, feather) = cut_mask(&req.input, &src, bg.feather.max(0.0), &bg.strokes)?;
    let edits = Edits { remove_bg: edits.remove_bg.map(|b| BgOptions { feather, ..b }), ..edits.clone() };
    edit::apply_with_mask((*src).clone(), &edits, Some(&mask)).map_err(|e| e.to_string())
}

/// Put the picture with every pending edit on the clipboard, without writing a file.
#[tauri::command]
pub async fn edit_copy(req: EditRequest) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || crate::clipboard::write_image(&render(&req, &req.edits()?)?))
        .await
        .map_err(|e| e.to_string())?
}

/// Apply every pending edit (flip/rotate, crop, resize, background) and write `<name>-edited.<ext>`.
#[tauri::command]
pub async fn edit_run(state: State<'_, AppState>, req: EditRequest) -> CmdResult<EditDone> {
    let pool = state.pool.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let started = Instant::now();
        let input = PathBuf::from(&req.input);
        let edits = req.edits()?;
        if edits.is_empty() {
            return Err("Nothing to apply yet".to_string());
        }
        let transparent = edits.remove_bg.is_some_and(|b| b.color.is_none());
        let ext = out_ext(&input, transparent);
        let stem = input.file_stem().map_or_else(|| "image".into(), |s| s.to_string_lossy().into_owned());
        let dir = req
            .output_dir
            .as_deref()
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .or_else(|| input.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let exact = req.output.as_deref().filter(|o| !o.is_empty()).map(PathBuf::from);
        let out = match &exact {
            Some(o) => o.clone(),
            None => pool.reserve(&dir.join(format!("{stem}-edited.{ext}")), req.overwrite),
        };
        // An exact target (often the source itself) is written next to it first and then moved over it.
        let write_to = match &exact {
            Some(o) => {
                let name = o.file_name().map_or_default(|n| n.to_string_lossy().into_owned());
                o.with_file_name(format!(".refract-tmp-{name}"))
            }
            None => out.clone(),
        };
        let result = (|| {
            let img = render(&req, &edits)?;
            let (width, height) = (img.width(), img.height());
            edit::save(img, &write_to).map_err(|e| e.to_string())?;
            if write_to != out {
                std::fs::rename(&write_to, &out).map_err(|e| e.to_string())?;
            }
            Ok::<_, String>((width, height))
        })();
        if exact.is_none() {
            pool.release(&out);
        }
        match result {
            Ok((width, height)) => {
                crate::watch::note_output(&out);
                Ok(EditDone {
                    output: out.to_string_lossy().into_owned(),
                    width,
                    height,
                    bytes: std::fs::metadata(&out).map_or(0, |m| m.len()),
                    elapsed_ms: started.elapsed().as_millis() as u64,
                })
            }
            Err(e) => {
                let _ = std::fs::remove_file(&write_to);
                Err(e)
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The last decoded source image, so that the preview, the background removal and the feather slider do not decode the
/// file again. A large photo takes a few hundred MB, so [`edit_close`] lets go of it.
type Decoded = Option<(String, std::time::SystemTime, Arc<DynamicImage>)>;
static DECODED: Mutex<Decoded> = Mutex::new(None);

fn decoded(path: &str) -> Result<Arc<DynamicImage>, String> {
    let mtime = std::fs::metadata(path).and_then(|m| m.modified()).map_err(|e| e.to_string())?;
    let mut slot = DECODED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((p, t, img)) = slot.as_ref()
        && p == path
        && *t == mtime
    {
        return Ok(img.clone());
    }
    let img = Arc::new(edit::open(Path::new(path)).map_err(|e| e.to_string())?);
    *slot = Some((path.to_string(), mtime, img.clone()));
    Ok(img)
}

/// The picture was closed in the editor: free the memory it needs.
#[tauri::command]
pub async fn edit_close() {
    *DECODED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    *TOUCHED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

/// The background mask of the last picture cut out (path, modified time): the preview runs the model once and
/// saving reuses that mask instead of running it again on the full picture.
static MASK: Mutex<Option<(String, std::time::SystemTime, Arc<image::GrayImage>)>> = Mutex::new(None);

fn bg_mask(path: &str, src: &DynamicImage) -> Result<Arc<image::GrayImage>, String> {
    let mtime = std::fs::metadata(path).and_then(|m| m.modified()).map_err(|e| e.to_string())?;
    if let Some((p, t, m)) = MASK.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref()
        && p == path
        && *t == mtime
    {
        return Ok(m.clone());
    }
    let mask = Arc::new(edit::model_mask(src).map_err(|e| e.to_string())?);
    *MASK.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((path.to_string(), mtime, mask.clone()));
    Ok(mask)
}

/// The last cut-out corrected by hand, so that a new stroke does not paint all earlier ones again.
struct Touched {
    path: String,
    mtime: std::time::SystemTime,
    feather: f32,
    strokes: Vec<Stroke>,
    result: TouchUp,
}
static TOUCHED: Mutex<Option<Touched>> = Mutex::new(None);

/// The mask to cut out with, and the feather still to be applied to it: the model's mask as it is, or the one
/// corrected with brush strokes (which has its feather already).
fn cut_mask(
    path: &str,
    src: &DynamicImage,
    feather: f32,
    strokes: &[StrokeReq],
) -> Result<(Arc<image::GrayImage>, f32), String> {
    let model = bg_mask(path, src)?;
    if strokes.is_empty() {
        return Ok((model, feather));
    }
    let strokes: Vec<Stroke> = strokes.iter().map(Stroke::from).collect();
    let mtime = std::fs::metadata(path).and_then(|m| m.modified()).map_err(|e| e.to_string())?;
    let mut slot = TOUCHED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (done, mut result) = match slot.take() {
        Some(t) if t.path == path && t.mtime == mtime && t.feather == feather && strokes.starts_with(&t.strokes) => {
            (t.strokes.len(), t.result)
        }
        _ => (0, TouchUp::new(src, &model, feather)),
    };
    for s in &strokes[done..] {
        result.paint(s);
    }
    let mask = Arc::new(result.mask().clone());
    *slot = Some(Touched { path: path.to_string(), mtime, feather, strokes, result });
    Ok((mask, 0.0))
}

/// Longest side of the background-removal preview.
const BG_PREVIEW_SIDE: u32 = 640;

/// Preview of the background removal: applies the pending geometric edits (flip, rotate, crop; a resize does not
/// change how the result looks, so it is skipped) and removes the background on a copy of at most 640 px.
/// Returns a PNG `data:` URL. Only the latest request matters: an older one still waiting is cancelled and errors
/// with "superseded".
#[tauri::command]
pub async fn edit_bg_preview(
    path: String,
    edits_before_bg: Option<EditsBeforeBg>,
    color: Option<String>,
    feather: Option<f32>,
    strokes: Option<Vec<StrokeReq>>,
) -> CmdResult<String> {
    static RUNNING: Mutex<Option<refract_core::CancelToken>> = Mutex::new(None);
    let token = refract_core::CancelToken::new();
    if let Some(prev) = RUNNING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).replace(token.clone()) {
        prev.cancel();
    }
    tauri::async_runtime::spawn_blocking(move || {
        let superseded = || "superseded".to_string();
        let color = match color.as_deref().filter(|c| !c.is_empty()) {
            Some(c) => Some(edit::parse_color(c).map_err(|e| e.to_string())?),
            None => None,
        };
        let e = edits_before_bg.unwrap_or_default();
        let edits = Edits {
            flip_h: e.flip_h,
            flip_v: e.flip_v,
            rotate: e.rotate,
            crop: e.crop.as_ref().map(|c| Rect { x: c.x, y: c.y, w: c.w, h: c.h }),
            ..Default::default()
        };
        let src = decoded(&path)?;
        if token.is_cancelled() {
            return Err(superseded());
        }
        // Geometry first at full size (cheap; crop coordinates are in full-size pixels), then shrink.
        let geo = if edits.is_empty() {
            src.clone()
        } else {
            Arc::new(edit::apply((*src).clone(), &edits).map_err(|e| e.to_string())?)
        };
        let small = if geo.width().max(geo.height()) > BG_PREVIEW_SIDE {
            geo.thumbnail(BG_PREVIEW_SIDE, BG_PREVIEW_SIDE)
        } else {
            (*geo).clone()
        };
        drop(geo);
        if token.is_cancelled() {
            return Err(superseded());
        }
        let opts = BgOptions { color, feather: feather.unwrap_or(0.0).max(0.0) };
        let out = if edits.is_empty() {
            // the whole picture: remember its mask for saving
            let (mask, feather) = cut_mask(&path, &src, opts.feather, &strokes.unwrap_or_default())?;
            let k = small.width() as f32 / src.width().max(1) as f32;
            edit::apply_mask(&small, &mask, &BgOptions { feather: feather * k, ..opts })
        } else {
            edit::remove_background_preview(&small, &opts, BG_PREVIEW_SIDE).map_err(|e| e.to_string())?
        };
        if token.is_cancelled() {
            return Err(superseded());
        }
        let mut buf = std::io::Cursor::new(Vec::new());
        out.write_to(&mut buf, image::ImageFormat::Png).map_err(|e| e.to_string())?;
        Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(buf.into_inner())))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The geometric edits that come before the background step.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditsBeforeBg {
    #[serde(default)]
    rotate: u16,
    #[serde(default)]
    flip_h: bool,
    #[serde(default)]
    flip_v: bool,
    crop: Option<CropRect>,
}

/// Text recognition on the picture as it is oriented in the editor, or on a part of it (`edits.crop`).
/// Uses the OCR engine built into Windows (the languages of the user profile) or macOS; no download needed.
#[tauri::command]
pub async fn edit_ocr(path: String, edits: Option<EditsBeforeBg>) -> CmdResult<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let e = edits.unwrap_or_default();
        let edits = Edits {
            flip_h: e.flip_h,
            flip_v: e.flip_v,
            rotate: e.rotate,
            crop: e.crop.as_ref().map(|c| Rect { x: c.x, y: c.y, w: c.w, h: c.h }),
            ..Default::default()
        };
        let src = decoded(&path)?;
        let img = if edits.is_empty() {
            src
        } else {
            Arc::new(edit::apply((*src).clone(), &edits).map_err(|e| e.to_string())?)
        };
        crate::ocr::recognize(&img)
    })
    .await
    .map_err(|e| e.to_string())?
}
