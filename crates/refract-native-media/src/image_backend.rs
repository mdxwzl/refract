//! `native-image`: raster ↔ raster conversion in-process.

use crate::imgio;
use refract_core::{
    Availability, Backend, COST_NATIVE, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest, edges_matrix,
};
use std::path::PathBuf;

pub struct NativeImage;

impl Backend for NativeImage {
    fn id(&self) -> &'static str {
        "native-image"
    }
    fn name(&self) -> &'static str {
        "Built-in image converter"
    }
    fn availability(&self) -> Availability {
        Availability::Ready
    }
    fn edges(&self) -> Vec<Edge> {
        edges_matrix(&imgio::read_formats(), imgio::WRITE_FORMATS, COST_NATIVE)
    }
    fn options(&self, _from: &Format, to: &Format) -> Vec<OptionSpec> {
        raster_options(to.id)
    }
    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        ctx.check_cancel()?;
        let img = imgio::load(req.input, req.from.id)?;
        ctx.progress(0.5);
        ctx.check_cancel()?;
        imgio::save(img, req.to.id, req.output, req.options)?;
        if !req.output.exists() {
            return Err(Error::other("encoder produced no file"));
        }
        ctx.progress(1.0);
        Ok(vec![req.output.to_path_buf()])
    }
}

/// Options that make sense when *writing* the raster format `to`.
pub fn raster_options(to: &str) -> Vec<OptionSpec> {
    let mut v = vec![
        OptionSpec::int("width", "Width (px)", 1, 32768, 0).help("Resize; keeps the aspect ratio if height is empty"),
        OptionSpec::int("height", "Height (px)", 1, 32768, 0).help("Resize; keeps the aspect ratio if width is empty"),
    ];
    match to {
        "jpg" => {
            v.push(OptionSpec::int("quality", "Quality", 1, 100, 85));
            v.push(
                OptionSpec::text("background", "Background", "#ffffff", "#rrggbb").help("Fill for transparent areas"),
            );
        }
        "webp" => {
            v.push(OptionSpec::int("quality", "Quality", 1, 100, 85));
            v.push(OptionSpec::bool("lossless", "Lossless", false));
        }
        "avif" => {
            v.push(OptionSpec::int("quality", "Quality", 1, 100, 80));
            v.push(
                OptionSpec::int("speed", "Encoder speed", 1, 10, 6)
                    .help("1 = slowest/smallest, 10 = fastest")
                    .advanced(),
            );
        }
        "bmp" | "ppm" | "pgm" | "pbm" | "pnm" => {
            v.push(
                OptionSpec::text("background", "Background", "#ffffff", "#rrggbb").help("Fill for transparent areas"),
            );
        }
        _ => {}
    }
    v
}
