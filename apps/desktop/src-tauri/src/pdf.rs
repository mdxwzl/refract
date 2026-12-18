//! PDF tools: info, OCR languages and the page operations (merge, split, extract, delete, rotate, OCR).

use std::path::{Path, PathBuf};
use std::time::Instant;

use refract_pdf::{MergeOptions, OcrOptions, PageFit, SplitMode};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::AppState;
use crate::jobs::Pool;

type CmdResult<T> = Result<T, String>;

#[tauri::command]
pub async fn pdf_info(path: String) -> CmdResult<refract_pdf::PdfInfo> {
    tauri::async_runtime::spawn_blocking(move || refract_pdf::info(Path::new(&path)).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

/// Small page previews as PNG data URLs; empty when pdfium is not available.
#[tauri::command]
pub async fn pdf_thumbs(path: String, max_pages: usize, height: u32) -> CmdResult<Vec<String>> {
    use base64::Engine;
    tauri::async_runtime::spawn_blocking(move || {
        let (_, pngs) = refract_native_media::pdf::render_thumbs(Path::new(&path), max_pages.min(60), height.clamp(32, 400))
            .unwrap_or_default();
        pngs.iter().map(|b| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(b))).collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// Installed Tesseract languages; an error (with the install hint) when Tesseract is missing.
#[tauri::command]
pub async fn pdf_langs() -> CmdResult<Vec<String>> {
    tauri::async_runtime::spawn_blocking(|| refract_pdf::tesseract_langs().map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum PdfOp {
    Merge { inputs: Vec<String>, a4: bool },
    Split { input: String, ranges: Option<String> },
    Extract { input: String, pages: String },
    Delete { input: String, pages: String },
    Rotate { input: String, angle: i32, pages: Option<String> },
    Ocr { input: String, lang: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfRequest {
    /// Job id: progress events and `cancel_job` use it.
    id: String,
    #[serde(flatten)]
    op: PdfOp,
    #[serde(default)]
    output_dir: Option<String>,
    #[serde(default)]
    overwrite: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfDone {
    outputs: Vec<String>,
    output_bytes: Option<u64>,
    elapsed_ms: u64,
    /// What was done, for the toast ("12 pages", "3 files").
    summary: String,
}

#[derive(Serialize, Clone)]
struct Progress {
    id: String,
    progress: f32,
}

fn plural(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// `<dir or input's folder>/<stem><suffix>.pdf`, free of other jobs and of existing files.
fn out_path(pool: &Pool, input: &Path, suffix: &str, dir: Option<&Path>, overwrite: bool) -> PathBuf {
    let stem = input.file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into());
    let d = dir.map(Path::to_path_buf).or_else(|| input.parent().map(Path::to_path_buf)).unwrap_or_default();
    pool.reserve(&d.join(format!("{stem}{suffix}.pdf")), overwrite)
}

fn run_op(pool: &Pool, req: &PdfRequest, ctx: &refract_core::Ctx) -> CmdResult<(Vec<PathBuf>, String)> {
    let dir = req.output_dir.as_deref().filter(|d| !d.is_empty()).map(PathBuf::from);
    let dir = dir.as_deref();
    let e = |e: refract_core::Error| e.to_string();
    match &req.op {
        PdfOp::Merge { inputs, a4 } => {
            let files: Vec<PathBuf> = inputs.iter().map(PathBuf::from).collect();
            let first = files.first().ok_or("nothing to merge")?;
            let d = dir.map(Path::to_path_buf).or_else(|| first.parent().map(Path::to_path_buf)).unwrap_or_default();
            let out = pool.reserve(&d.join("merged.pdf"), req.overwrite);
            let opts = MergeOptions { fit: if *a4 { PageFit::A4 } else { PageFit::Image } };
            match refract_pdf::merge(&files, &out, &opts, ctx) {
                Ok(n) => Ok((vec![out], plural(n as usize, "page"))),
                Err(x) => {
                    pool.release(&out);
                    Err(e(x))
                }
            }
        }
        PdfOp::Split { input, ranges } => {
            let input = PathBuf::from(input);
            let stem = input.file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
            let d = dir.map(Path::to_path_buf).or_else(|| input.parent().map(Path::to_path_buf)).unwrap_or_default();
            let folder = pool.reserve(&d.join(format!("{stem}-split")), false);
            let mode = match ranges.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
                Some(r) => SplitMode::Ranges(r.to_string()),
                None => SplitMode::EveryPage,
            };
            let r = refract_pdf::split(&input, &folder, &mode, ctx);
            pool.release(&folder);
            let files = r.map_err(e)?;
            let n = files.len();
            Ok((files, plural(n, "file")))
        }
        PdfOp::Extract { input, pages } | PdfOp::Delete { input, pages } => {
            let input = PathBuf::from(input);
            let total = refract_pdf::page_count(&input).map_err(e)?;
            let list = refract_pdf::parse_pages(pages, total).map_err(e)?;
            let slug = refract_pdf::pages_slug(&list);
            let keep = matches!(req.op, PdfOp::Extract { .. });
            let suffix = if keep { format!("-pages-{slug}") } else { format!("-without-{slug}") };
            let out = out_path(pool, &input, &suffix, dir, req.overwrite);
            let r = if keep {
                refract_pdf::extract_pages(&input, &list, &out)
            } else {
                refract_pdf::delete_pages(&input, &list, &out)
            };
            if let Err(x) = r {
                pool.release(&out);
                let _ = std::fs::remove_file(&out);
                return Err(e(x));
            }
            let n = if keep { list.len() as u32 } else { total - list.len() as u32 };
            Ok((vec![out], plural(n as usize, "page")))
        }
        PdfOp::Rotate { input, angle, pages } => {
            let input = PathBuf::from(input);
            let total = refract_pdf::page_count(&input).map_err(e)?;
            let list = match pages.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
                Some(p) => Some(refract_pdf::parse_pages(p, total).map_err(e)?),
                None => None,
            };
            let out = out_path(pool, &input, "-rotated", dir, req.overwrite);
            if let Err(x) = refract_pdf::rotate(&input, list.as_deref(), *angle, &out) {
                pool.release(&out);
                return Err(e(x));
            }
            let n = list.map_or(total as usize, |l| l.len());
            Ok((vec![out], plural(n as usize, "page")))
        }
        PdfOp::Ocr { input, lang } => {
            let input = PathBuf::from(input);
            let out = out_path(pool, &input, "-ocr", dir, req.overwrite);
            let opts = OcrOptions { lang: lang.clone(), ..Default::default() };
            match refract_pdf::ocr(&input, &out, &opts, ctx) {
                Ok(n) => Ok((vec![out], plural(n as usize, "page"))),
                Err(x) => {
                    pool.release(&out);
                    let _ = std::fs::remove_file(&out);
                    Err(e(x))
                }
            }
        }
    }
}

/// Run one PDF operation. Progress arrives as `pdf-progress` events; cancel with `cancel_job(id)`.
#[tauri::command]
pub async fn pdf_run(handle: AppHandle, state: State<'_, AppState>, req: PdfRequest) -> CmdResult<PdfDone> {
    let pool = state.pool.clone();
    let token = pool.token(&req.id);
    let task = tauri::async_runtime::spawn_blocking(move || {
        let scratch = std::env::temp_dir().join(format!("refract-pdf-{}-{}", std::process::id(), req.id));
        let _ = std::fs::create_dir_all(&scratch);
        let progress = |f: f32| {
            let _ = handle.emit("pdf-progress", Progress { id: req.id.clone(), progress: f });
        };
        let ctx = refract_core::Ctx::new(&progress, &token, &scratch);
        let started = Instant::now();
        let r = run_op(&pool, &req, &ctx);
        let _ = std::fs::remove_dir_all(&scratch);
        pool.forget(&req.id);
        let (outs, summary) = r?;
        for o in &outs {
            pool.release(o);
            crate::watch::note_output(o);
        }
        Ok(PdfDone {
            output_bytes: outs.first().and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len()),
            outputs: outs.iter().map(|p| s(p)).collect(),
            elapsed_ms: started.elapsed().as_millis() as u64,
            summary,
        })
    });
    task.await.map_err(|e| e.to_string())?
}
