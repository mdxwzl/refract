//! `native-svg`: SVG / SVGZ → raster images and PDF via resvg / svg2pdf.

use crate::image_backend::raster_options;
use crate::{imgio, util};
use refract_core::{
    Availability, Backend, COST_NATIVE, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest, edges_matrix,
};
use resvg::{tiny_skia, usvg};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

pub struct NativeSvg;

const MAX_DIM: u32 = 16384;

fn system_fonts() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    })
    .clone()
}

fn parse(req: &StepRequest) -> Result<usvg::Tree> {
    let data = std::fs::read(req.input)?;
    let opt = usvg::Options {
        resources_dir: req.input.parent().map(std::path::Path::to_path_buf),
        fontdb: system_fonts(),
        ..usvg::Options::default()
    };
    usvg::Tree::from_data(&data, &opt).map_err(|e| Error::Other(format!("invalid SVG: {e}")))
}

impl Backend for NativeSvg {
    fn id(&self) -> &'static str {
        "native-svg"
    }
    fn name(&self) -> &'static str {
        "Built-in SVG renderer (resvg)"
    }
    fn availability(&self) -> Availability {
        Availability::Ready
    }
    fn edges(&self) -> Vec<Edge> {
        let mut v = edges_matrix(&["svg", "svgz"], crate::imgio::WRITE_FORMATS, COST_NATIVE);
        v.extend(edges_matrix(&["svg", "svgz"], &["pdf"], COST_NATIVE));
        v.push(Edge::new("svg", "svgz", COST_NATIVE));
        v.push(Edge::new("svgz", "svg", COST_NATIVE));
        v
    }
    fn options(&self, _from: &Format, to: &Format) -> Vec<OptionSpec> {
        match to.id {
            "svg" | "svgz" => Vec::new(),
            "pdf" => vec![
                OptionSpec::int("dpi", "DPI", 24, 1200, 96)
                    .help("Resolution the SVG pixel size is interpreted at")
                    .advanced(),
            ],
            t => {
                let mut v = raster_options(t);
                v.insert(
                    0,
                    OptionSpec::int("dpi", "DPI", 24, 1200, 96).help("Rendering resolution (96 = natural size)"),
                );
                if !v.iter().any(|o| o.key == "background") {
                    v.push(OptionSpec::text("background", "Background", "transparent", "#rrggbb"));
                }
                v
            }
        }
    }
    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        ctx.check_cancel()?;
        let out = req.output.to_path_buf();
        match (req.from.id, req.to.id) {
            ("svg", "svgz") => {
                let data = std::fs::read(req.input)?;
                let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
                enc.write_all(&data)?;
                std::fs::write(&out, enc.finish()?)?;
            }
            ("svgz", "svg") => {
                let data = std::fs::read(req.input)?;
                let mut s = Vec::new();
                flate2::read::GzDecoder::new(&data[..]).read_to_end(&mut s).map_err(Error::other)?;
                std::fs::write(&out, s)?;
            }
            (_, "pdf") => {
                let tree = parse(req)?;
                ctx.progress(0.3);
                let dpi = req.options.f64_or("dpi", 96.0).clamp(24.0, 1200.0) as f32;
                let pdf = svg2pdf::to_pdf(&tree, svg2pdf::ConversionOptions::default(), svg2pdf::PageOptions { dpi })
                    .map_err(|e| Error::Other(format!("SVG → PDF failed: {e}")))?;
                std::fs::write(&out, pdf)?;
            }
            (_, to) => {
                let tree = parse(req)?;
                ctx.progress(0.3);
                let img = render(&tree, req)?;
                ctx.progress(0.8);
                // Size options were applied while rendering.
                let mut opts = req.options.clone();
                opts.0.remove("width");
                opts.0.remove("height");
                imgio::save(img, to, &out, &opts)?;
            }
        }
        ctx.progress(1.0);
        Ok(vec![out])
    }
}

fn render(tree: &usvg::Tree, req: &StepRequest) -> Result<image::DynamicImage> {
    let dpi = req.options.f64_or("dpi", 96.0).clamp(24.0, 1200.0) as f32;
    let size = tree.size();
    let k = dpi / 96.0;
    let (bw, bh) = (size.width() * k, size.height() * k);
    let (w, h) = match util::target_size(bw.round().max(1.0) as u32, bh.round().max(1.0) as u32, req.options) {
        Some(t) => t,
        None => (bw.round().max(1.0) as u32, bh.round().max(1.0) as u32),
    };
    if w > MAX_DIM || h > MAX_DIM || (w as u64 * h as u64) > 200_000_000 {
        return Err(Error::other(format!("rendered size {w}x{h} is too large")));
    }
    let mut pixmap = tiny_skia::Pixmap::new(w, h).ok_or_else(|| Error::other("cannot allocate the render surface"))?;
    if let Some(s) = req.options.str("background")
        && !s.eq_ignore_ascii_case("transparent")
        && !s.eq_ignore_ascii_case("none")
        && let Some(c) = util::parse_color(s)
    {
        pixmap.fill(tiny_skia::Color::from_rgba8(c[0], c[1], c[2], 255));
    }
    let ts = tiny_skia::Transform::from_scale(w as f32 / size.width(), h as f32 / size.height());
    resvg::render(tree, ts, &mut pixmap.as_mut());
    let mut buf = Vec::with_capacity((w * h * 4) as usize);
    for p in pixmap.pixels() {
        let c = p.demultiply();
        buf.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    image::RgbaImage::from_raw(w, h, buf)
        .map(image::DynamicImage::ImageRgba8)
        .ok_or_else(|| Error::other("render buffer size mismatch"))
}
