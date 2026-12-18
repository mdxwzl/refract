//! PDF backends: images → PDF (lopdf), PDF → images / text (pdfium, loaded at runtime),
//! and a pure-Rust PDF → text fallback (`pdf-extract`).
//!
//! pdfium is looked up (in this order) next to the running executable, in
//! `<exe dir>/pdfium/`, in `<managed tools dir>/pdfium/` (see `refract_core::tools::managed_dir`)
//! and `<managed tools dir>/`, and finally in the system library search path.

use crate::{image_backend::raster_options, imgio, util};
use image::{DynamicImage, ImageDecoder, ImageReader};
use lopdf::{Dictionary, Document, Object, Stream, dictionary};
use pdfium_render::prelude::*;
use refract_core::{
    Availability, Backend, COST_NATIVE, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest, edges_matrix,
    numbered_output,
};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

// ───────────────────────────── images → PDF ─────────────────────────────

pub struct ImagesToPdf;

impl Backend for ImagesToPdf {
    fn id(&self) -> &'static str {
        "native-pdf-create"
    }
    fn name(&self) -> &'static str {
        "Built-in image → PDF"
    }
    fn availability(&self) -> Availability {
        Availability::Ready
    }
    fn edges(&self) -> Vec<Edge> {
        edges_matrix(&imgio::read_formats(), &["pdf"], COST_NATIVE)
    }
    fn options(&self, _from: &Format, _to: &Format) -> Vec<OptionSpec> {
        vec![
            OptionSpec::int("dpi", "Image DPI", 24, 1200, 150).help("Sets the page size: pixels / DPI inches"),
            OptionSpec::text("background", "Background", "#ffffff", "#rrggbb")
                .help("Fill for transparent areas")
                .advanced(),
        ]
    }
    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        ctx.check_cancel()?;
        let dpi = req.options.f64_or("dpi", 150.0).clamp(24.0, 1200.0);
        let embed = if req.from.id == "jpg" { jpeg_passthrough(req.input) } else { None };
        let (w, h, doc_parts) = match embed {
            Some(j) => (j.width, j.height, ImageData::Jpeg(j)),
            None => {
                let img = imgio::load(req.input, req.from.id)?;
                ctx.progress(0.4);
                (img.width(), img.height(), ImageData::Decoded(img))
            }
        };
        ctx.check_cancel()?;
        write_pdf(req.output, w, h, dpi, None, doc_parts, util::background(req.options))?;
        ctx.progress(1.0);
        Ok(vec![req.output.to_path_buf()])
    }
}

/// Write a one-page PDF holding the image at `input` (canonical format id `id`).
///
/// `page` is the page size in points to fit the image into (centred, aspect kept, portrait or landscape
/// to match the image); `None` makes the page exactly as large as the image at `dpi`.
pub fn image_to_pdf(input: &Path, id: &str, output: &Path, dpi: f64, page: Option<(f64, f64)>) -> Result<()> {
    let dpi = dpi.clamp(24.0, 1200.0);
    let embed = if id == "jpg" { jpeg_passthrough(input) } else { None };
    let (w, h, data) = match embed {
        Some(j) => (j.width, j.height, ImageData::Jpeg(j)),
        None => {
            let img = imgio::load(input, id)?;
            (img.width(), img.height(), ImageData::Decoded(img))
        }
    };
    // A fixed page turns to landscape for wide images.
    let page = page.map(|(pw, ph)| if w > h { (pw.max(ph), pw.min(ph)) } else { (pw.min(ph), pw.max(ph)) });
    // Pages with a fixed size get a white background where the image is transparent.
    let bg = page.map(|_| [255, 255, 255]);
    write_pdf(output, w, h, dpi, page, data, bg)
}

struct JpegInfo {
    data: Vec<u8>,
    width: u32,
    height: u32,
    gray: bool,
}

enum ImageData {
    Jpeg(JpegInfo),
    Decoded(DynamicImage),
}

/// If the JPEG can be embedded as-is (1 or 3 components, no EXIF rotation), return it.
fn jpeg_passthrough(path: &Path) -> Option<JpegInfo> {
    let data = std::fs::read(path).ok()?;
    let (width, height, comps) = jpeg_sof(&data)?;
    if comps != 1 && comps != 3 {
        return None;
    }
    let mut dec = ImageReader::with_format(BufReader::new(File::open(path).ok()?), image::ImageFormat::Jpeg)
        .into_decoder()
        .ok()?;
    if dec.orientation().ok()? != image::metadata::Orientation::NoTransforms {
        return None;
    }
    Some(JpegInfo { data, width, height, gray: comps == 1 })
}

/// Find the SOF marker and return (width, height, components).
fn jpeg_sof(d: &[u8]) -> Option<(u32, u32, u8)> {
    if d.len() < 4 || d[0] != 0xFF || d[1] != 0xD8 {
        return None;
    }
    let mut i = 2;
    while i + 4 <= d.len() {
        if d[i] != 0xFF {
            i += 1;
            continue;
        }
        let m = d[i + 1];
        if m == 0xFF {
            i += 1;
            continue;
        }
        if (0xD0..=0xD9).contains(&m) || m == 0x01 {
            i += 2;
            continue;
        }
        let len = u16::from_be_bytes([d[i + 2], d[i + 3]]) as usize;
        if matches!(m, 0xC0..=0xC2) {
            let s = d.get(i + 4..i + 4 + 6)?;
            let h = u16::from_be_bytes([s[1], s[2]]) as u32;
            let w = u16::from_be_bytes([s[3], s[4]]) as u32;
            return Some((w, h, s[5]));
        }
        i += 2 + len;
    }
    None
}

fn write_pdf(
    out: &Path,
    w: u32,
    h: u32,
    dpi: f64,
    page: Option<(f64, f64)>,
    data: ImageData,
    bg: Option<[u8; 3]>,
) -> Result<()> {
    let mut doc = Document::with_version("1.5");
    let mut img_dict = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Image",
        "Width" => w as i64,
        "Height" => h as i64,
        "BitsPerComponent" => 8,
    };
    let img_stream = match data {
        ImageData::Jpeg(j) => {
            img_dict.set("ColorSpace", if j.gray { "DeviceGray" } else { "DeviceRGB" });
            img_dict.set("Filter", "DCTDecode");
            Stream::new(img_dict, j.data)
        }
        ImageData::Decoded(img) => {
            let has_alpha = img.color().has_alpha();
            if has_alpha && bg.is_none() {
                // Keep transparency as a soft mask.
                let rgba = img.to_rgba8();
                let mut rgb = Vec::with_capacity((w * h * 3) as usize);
                let mut alpha = Vec::with_capacity((w * h) as usize);
                for p in rgba.pixels() {
                    rgb.extend_from_slice(&p.0[..3]);
                    alpha.push(p.0[3]);
                }
                let mask_dict = dictionary! {
                    "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64,
                    "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
                };
                let mut mask = Stream::new(mask_dict, alpha);
                let _ = mask.compress();
                let mask_id = doc.add_object(mask);
                img_dict.set("ColorSpace", "DeviceRGB");
                img_dict.set("SMask", Object::Reference(mask_id));
                Stream::new(img_dict, rgb)
            } else if img.color().has_color() {
                img_dict.set("ColorSpace", "DeviceRGB");
                Stream::new(img_dict, imgio::flatten(&img, bg).into_raw())
            } else {
                img_dict.set("ColorSpace", "DeviceGray");
                let l = DynamicImage::ImageRgb8(imgio::flatten(&img, bg)).to_luma8();
                Stream::new(img_dict, l.into_raw())
            }
        }
    };
    let mut img_stream = img_stream;
    if !img_stream.dict.has(b"Filter") {
        let _ = img_stream.compress();
    }
    let img_id = doc.add_object(img_stream);

    let (iw, ih) = (w as f64 * 72.0 / dpi, h as f64 * 72.0 / dpi);
    let (pw, ph, x, y, iw, ih) = match page {
        Some((pw, ph)) => {
            let k = (pw / iw).min(ph / ih);
            let (iw, ih) = (iw * k, ih * k);
            (pw, ph, (pw - iw) / 2.0, (ph - ih) / 2.0, iw, ih)
        }
        None => (iw, ih, 0.0, 0.0, iw, ih),
    };
    let content = format!("q {iw:.3} 0 0 {ih:.3} {x:.3} {y:.3} cm /Im0 Do Q");
    let mut cs = Stream::new(Dictionary::new(), content.into_bytes());
    let _ = cs.compress();
    let content_id = doc.add_object(cs);

    let pages_id = doc.new_object_id();
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), Object::Real(pw), Object::Real(ph)],
        "Contents" => content_id,
        "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => img_id } },
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1 }),
    );
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    doc.save(out).map_err(Error::other)?;
    Ok(())
}

// ───────────────────────────── pdfium ─────────────────────────────

fn pdfium_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        dirs.push(exe_dir.join("pdfium"));
        dirs.push(exe_dir);
    }
    if let Some(m) = refract_core::tools::managed_dir() {
        dirs.push(m.join("pdfium"));
        dirs.push(m);
    }
    dirs
}

fn pdfium_in_dirs() -> Option<PathBuf> {
    pdfium_dirs().into_iter().map(|d| Pdfium::pdfium_platform_library_name_at_path(&d)).find(|p| p.is_file())
}

fn pdfium_available() -> bool {
    pdfium_in_dirs().is_some() || Pdfium::bind_to_system_library().is_ok()
}

fn bind_pdfium() -> Result<Pdfium> {
    if let Some(p) = pdfium_in_dirs()
        && let Ok(b) = Pdfium::bind_to_library(&p)
    {
        return Ok(Pdfium::new(b));
    }
    Pdfium::bind_to_system_library()
        .map(Pdfium::new)
        .map_err(|e| Error::tool("pdfium", format!("could not load the pdfium library: {e}")))
}

/// Renders up to `max_pages` pages as small PNGs (`height` px tall). Empty when pdfium is unavailable.
/// Returns `(total_pages, pngs)`.
pub fn render_thumbs(input: &Path, max_pages: usize, height: u32) -> Result<(usize, Vec<Vec<u8>>)> {
    if !pdfium_available() {
        return Ok((0, Vec::new()));
    }
    let pdfium = bind_pdfium()?;
    let doc = pdfium.load_pdf_from_file(input, None).map_err(pdfium_err)?;
    let total = doc.pages().len() as usize;
    let mut out = Vec::new();
    for idx in 0..total.min(max_pages) {
        let page = doc.pages().get(idx as i32).map_err(pdfium_err)?;
        let bitmap = page
            .render_with_config(&PdfRenderConfig::new().set_target_height(height as i32).set_maximum_width(height as i32 * 4))
            .map_err(pdfium_err)?;
        let img = bitmap.as_image().map_err(pdfium_err)?;
        let mut buf = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png).map_err(Error::other)?;
        out.push(buf);
    }
    Ok((total, out))
}

fn pdfium_err(e: PdfiumError) -> Error {
    Error::tool("pdfium", format!("{e}"))
}

/// Parse "1-3,5,8-" into sorted unique 0-based indices (clamped to `count`).
pub(crate) fn parse_pages(spec: &str, count: usize) -> Result<Vec<usize>> {
    let bad =
        || Error::InvalidOption { key: "pages".into(), message: format!("cannot parse '{spec}' (use e.g. 1-3,5)") };
    let mut v = Vec::new();
    for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => {
                let a = if a.trim().is_empty() { 1 } else { a.trim().parse::<usize>().map_err(|_| bad())? };
                let b = if b.trim().is_empty() { count } else { b.trim().parse::<usize>().map_err(|_| bad())? };
                (a, b)
            }
            None => {
                let n = part.parse::<usize>().map_err(|_| bad())?;
                (n, n)
            }
        };
        if a == 0 || b < a {
            return Err(bad());
        }
        v.extend((a..=b.min(count)).map(|n| n - 1));
    }
    v.sort_unstable();
    v.dedup();
    if v.is_empty() {
        return Err(Error::InvalidOption {
            key: "pages".into(),
            message: format!("'{spec}' selects no pages (document has {count})"),
        });
    }
    Ok(v)
}

pub struct PdfiumPages;

const PDF_IMAGE_TARGETS: &[&str] = &["png", "jpg", "webp", "bmp", "tiff", "gif", "avif"];

impl Backend for PdfiumPages {
    fn id(&self) -> &'static str {
        "native-pdf"
    }
    fn name(&self) -> &'static str {
        "PDFium"
    }
    fn availability(&self) -> Availability {
        if pdfium_available() {
            Availability::Ready
        } else {
            Availability::Missing {
                tool: "pdfium".into(),
                hint: "Place pdfium.dll (pdfium-binaries) next to the program, in a 'pdfium' folder beside it, or in the refract tools directory.".into(),
            }
        }
    }
    fn edges(&self) -> Vec<Edge> {
        let mut v: Vec<Edge> =
            edges_matrix(&["pdf"], PDF_IMAGE_TARGETS, COST_NATIVE).into_iter().map(Edge::multi).collect();
        v.push(Edge::new("pdf", "txt", COST_NATIVE));
        v
    }
    fn options(&self, _from: &Format, to: &Format) -> Vec<OptionSpec> {
        if to.id == "txt" {
            return vec![OptionSpec::text("pages", "Pages", "", "1-3,5").help("Empty = all pages")];
        }
        let mut v = vec![
            OptionSpec::int("dpi", "DPI", 24, 1200, 150),
            OptionSpec::text("pages", "Pages", "", "1-3,5").help("Empty = all pages"),
        ];
        v.extend(raster_options(to.id).into_iter().filter(|o| o.key != "width" && o.key != "height"));
        v
    }
    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        ctx.check_cancel()?;
        let pdfium = bind_pdfium()?;
        let doc = pdfium.load_pdf_from_file(req.input, None).map_err(pdfium_err)?;
        let count = doc.pages().len() as usize;
        if count == 0 {
            return Err(Error::other("the PDF has no pages"));
        }
        let pages = match req.options.str("pages").filter(|s| !s.trim().is_empty()) {
            Some(s) => parse_pages(s, count)?,
            None => (0..count).collect(),
        };
        if req.to.id == "txt" {
            let mut text = String::new();
            for (n, idx) in pages.iter().enumerate() {
                ctx.check_cancel()?;
                let page = doc.pages().get(*idx as i32).map_err(pdfium_err)?;
                let t = page.text().map_err(pdfium_err)?;
                if n > 0 {
                    text.push_str("\n\n");
                }
                text.push_str(t.all().trim_end());
                ctx.progress((n + 1) as f32 / pages.len() as f32);
            }
            std::fs::write(req.output, text)?;
            return Ok(vec![req.output.to_path_buf()]);
        }
        let dpi = req.options.f64_or("dpi", 150.0).clamp(24.0, 1200.0);
        let mut written = Vec::new();
        let total = pages.len();
        for (n, idx) in pages.iter().enumerate() {
            ctx.check_cancel()?;
            let page = doc.pages().get(*idx as i32).map_err(pdfium_err)?;
            let px = ((page.width().value as f64 * dpi / 72.0).round() as i32).clamp(1, 20000);
            let bitmap = page
                .render_with_config(&PdfRenderConfig::new().set_target_width(px).set_maximum_height(20000))
                .map_err(pdfium_err)?;
            let img = bitmap.as_image().map_err(pdfium_err)?;
            let out = if total == 1 { req.output.to_path_buf() } else { numbered_output(req.output, idx + 1) };
            let mut opts = req.options.clone();
            opts.0.remove("width");
            opts.0.remove("height");
            imgio::save(img, req.to.id, &out, &opts)?;
            written.push(out);
            ctx.progress((n + 1) as f32 / total as f32);
        }
        Ok(written)
    }
}

// ───────────────────────────── pure-Rust text extraction ─────────────────────────────

pub struct PdfText;

impl Backend for PdfText {
    fn id(&self) -> &'static str {
        "native-pdf-text"
    }
    fn name(&self) -> &'static str {
        "Built-in PDF text extractor"
    }
    fn availability(&self) -> Availability {
        Availability::Ready
    }
    fn edges(&self) -> Vec<Edge> {
        vec![Edge::new("pdf", "txt", COST_NATIVE + 5)]
    }
    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        ctx.check_cancel()?;
        let text = util::guard("PDF text extractor", || pdf_extract::extract_text(req.input).map_err(Error::other))?;
        std::fs::write(req.output, text.trim())?;
        ctx.progress(1.0);
        Ok(vec![req.output.to_path_buf()])
    }
}
