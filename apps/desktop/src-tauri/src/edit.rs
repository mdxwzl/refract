//! Light image editing for the Edit image view: a preview and one command that applies all pending edits.

use std::path::{Path, PathBuf};
use std::time::Instant;

use base64::Engine as _;
use image::DynamicImage;
use refract_native_media::edit::{self, BgOptions, Edits, Rect, ResizeSpec};
use serde::{Deserialize, Serialize};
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
        let img = edit::open(p).map_err(|e| e.to_string())?;
        let (width, height) = (img.width(), img.height());
        let small = if width > 1000 || height > 800 { img.thumbnail(1000, 800) } else { img };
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
    let ext = input.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "jpeg" | "jpe" => "jpg".into(),
        "png" | "jpg" | "webp" | "gif" | "bmp" | "tiff" | "tif" | "avif" | "qoi" | "tga" => ext,
        _ => "png".into(),
    }
}

/// Apply every pending edit (flip/rotate, crop, resize, background) and write `<name>-edited.<ext>`.
#[tauri::command]
pub async fn edit_run(state: State<'_, AppState>, req: EditRequest) -> CmdResult<EditDone> {
    let pool = state.pool.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let started = Instant::now();
        let input = PathBuf::from(&req.input);
        let color = match req.remove_bg.as_ref().and_then(|b| b.color.as_deref()) {
            Some(c) => Some(edit::parse_color(c).map_err(|e| e.to_string())?),
            None => None,
        };
        let edits = Edits {
            flip_h: req.flip_h,
            flip_v: req.flip_v,
            rotate: req.rotate,
            crop: req.crop.as_ref().map(|c| Rect { x: c.x, y: c.y, w: c.w, h: c.h }),
            resize: req.resize.as_ref().map(|r| match *r {
                ResizeReq::Width { w } => ResizeSpec::Width(w),
                ResizeReq::Height { h } => ResizeSpec::Height(h),
                ResizeReq::Percent { percent } => ResizeSpec::Percent(percent),
                ResizeReq::Fit { w, h } => ResizeSpec::Fit(w, h),
                ResizeReq::Exact { w, h } => ResizeSpec::Exact(w, h),
            }),
            remove_bg: req.remove_bg.as_ref().map(|b| BgOptions { color, feather: b.feather.max(0.0) }),
        };
        if edits.is_empty() {
            return Err("Nothing to apply yet".to_string());
        }
        let transparent = edits.remove_bg.is_some_and(|b| b.color.is_none());
        let ext = out_ext(&input, transparent);
        let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "image".into());
        let dir = req
            .output_dir
            .as_deref()
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .or_else(|| input.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let out = pool.reserve(&dir.join(format!("{stem}-edited.{ext}")), req.overwrite);
        let result = (|| {
            let img = edit::open(&input).map_err(|e| e.to_string())?;
            let img = edit::apply(img, &edits).map_err(|e| e.to_string())?;
            let (width, height) = (img.width(), img.height());
            edit::save(img, &out).map_err(|e| e.to_string())?;
            Ok::<_, String>((width, height))
        })();
        pool.release(&out);
        match result {
            Ok((width, height)) => {
                crate::watch::note_output(&out);
                Ok(EditDone {
                    output: out.to_string_lossy().into_owned(),
                    width,
                    height,
                    bytes: std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0),
                    elapsed_ms: started.elapsed().as_millis() as u64,
                })
            }
            Err(e) => {
                let _ = std::fs::remove_file(&out);
                Err(e)
            }
        }
    })
    .await
    .map_err(|e| e.to_string())?
}
