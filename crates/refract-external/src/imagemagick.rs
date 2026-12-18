//! `ImageMagick`: the long tail of raster image formats.

use refract_core::{
    Availability, Backend, COST_EXTERNAL, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest, tools,
};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub struct ImageMagick;

/// Common formats the native backends already cover (we skip pairs within this set).
static COMMON: &[&str] = &["png", "jpg", "webp", "tiff", "bmp", "gif"];
/// Rare formats `ImageMagick` can read.
static RARE_READ: &[&str] = &[
    "xcf", "pcx", "jp2", "sgi", "xbm", "xpm", "psd", "heic", "avif", "jxl", "dds", "tga", "icns", "cur", "djvu", "ps",
    "eps",
];
/// Rare formats `ImageMagick` can write.
static RARE_WRITE: &[&str] = &["jp2", "pcx", "sgi", "xbm", "xpm", "avif", "heic", "jxl", "dds", "tga", "icns", "psd"];
/// Vector/document sources rendered through Ghostscript at a density.
static NEEDS_DENSITY: &[&str] = &["ps", "eps", "djvu"];
/// Targets without alpha: flatten onto white.
static NO_ALPHA: &[&str] = &["jpg", "bmp", "xbm", "pcx", "sgi"];
static LOSSY_QUALITY: &[&str] = &["jpg", "webp", "jp2", "avif", "heic", "jxl"];

/// `ImageMagick` coder name used as an output prefix.
fn coder(id: &str) -> &str {
    match id {
        "jpg" => "jpeg",
        other => other,
    }
}

pub(crate) fn build_args(
    input: &Path,
    output: &Path,
    from: &str,
    to: &str,
    quality: Option<i64>,
    dpi: i64,
) -> Vec<OsString> {
    let mut a: Vec<OsString> = Vec::new();
    if NEEDS_DENSITY.contains(&from) {
        a.push("-density".into());
        a.push(dpi.clamp(10, 1200).to_string().into());
    }
    // `[0]` = first frame / page / layer composite.
    let mut i = input.as_os_str().to_owned();
    i.push("[0]");
    a.push(i);
    if NO_ALPHA.contains(&to) {
        a.extend(["-background", "white", "-alpha", "remove", "-alpha", "off"].map(OsString::from));
    }
    if let Some(q) = quality.filter(|_| LOSSY_QUALITY.contains(&to)) {
        a.push("-quality".into());
        a.push(q.clamp(1, 100).to_string().into());
    }
    let mut o = OsString::from(format!("{}:", coder(to)));
    o.push(output.as_os_str());
    a.push(o);
    a
}

impl Backend for ImageMagick {
    fn id(&self) -> &'static str {
        "imagemagick"
    }
    fn name(&self) -> &'static str {
        "ImageMagick"
    }
    fn availability(&self) -> Availability {
        crate::availability("magick")
    }

    fn edges(&self) -> Vec<Edge> {
        let cost = COST_EXTERNAL + 5;
        let mut v = Vec::new();
        // PostScript input is delegated to Ghostscript; skip it when gs is missing.
        let has_gs = refract_core::tools::find("gs").is_some();
        let sources: Vec<&'static str> =
            COMMON.iter().chain(RARE_READ).copied().filter(|s| has_gs || !matches!(*s, "ps" | "eps")).collect();
        let targets: Vec<&'static str> = COMMON.iter().chain(RARE_WRITE).copied().collect();
        for f in &sources {
            for t in &targets {
                if f == t || (COMMON.contains(f) && COMMON.contains(t)) {
                    continue;
                }
                v.push(Edge::new(f, t, cost));
            }
        }
        v
    }

    fn options(&self, from: &Format, to: &Format) -> Vec<OptionSpec> {
        let mut v = Vec::new();
        if LOSSY_QUALITY.contains(&to.id) {
            v.push(OptionSpec::int("quality", "Quality", 1, 100, 90));
        }
        if NEEDS_DENSITY.contains(&from.id) {
            v.push(OptionSpec::int("dpi", "Render resolution (DPI)", 10, 1200, 150));
        }
        v
    }

    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        let exe = crate::tool_path("magick")?;
        let args = build_args(
            req.input,
            req.output,
            req.from.id,
            req.to.id,
            req.options.i64("quality"),
            req.options.i64_or("dpi", 150),
        );
        let mut cmd = tools::command(&exe);
        cmd.args(&args);
        ctx.check_cancel()?;
        tools::run("ImageMagick", cmd, ctx.cancel_token())?;
        if !req.output.is_file() {
            return Err(Error::tool("ImageMagick", "finished but produced no output file"));
        }
        Ok(vec![req.output.to_path_buf()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: Vec<OsString>) -> Vec<String> {
        v.into_iter().map(|x| x.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn edges_known() {
        crate::testutil::assert_edges_known(&ImageMagick);
    }

    #[test]
    fn no_common_pairs() {
        assert!(!ImageMagick.edges().iter().any(|e| e.from == "png" && e.to == "jpg"));
        assert!(ImageMagick.edges().iter().any(|e| e.from == "xcf" && e.to == "png"));
        assert!(ImageMagick.edges().iter().any(|e| e.from == "png" && e.to == "jp2"));
    }

    #[test]
    fn xcf_to_jpg() {
        let a = s(build_args(Path::new("a.xcf"), Path::new("o.jpg"), "xcf", "jpg", Some(80), 150));
        assert_eq!(a[0], "a.xcf[0]");
        assert!(a.windows(2).any(|w| w == ["-quality", "80"]));
        assert!(a.contains(&"-alpha".to_string()));
        assert_eq!(a.last().unwrap(), "jpeg:o.jpg");
    }

    #[test]
    fn eps_density_and_no_quality() {
        let a = s(build_args(Path::new("a.eps"), Path::new("o.png"), "eps", "png", Some(80), 300));
        assert_eq!(&a[..3], ["-density", "300", "a.eps[0]"]);
        assert!(!a.contains(&"-quality".to_string()));
        assert_eq!(a.last().unwrap(), "png:o.png");
    }
}
