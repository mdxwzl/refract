//! Inkscape (1.x command line): vector ↔ vector and vector → raster.

use refract_core::{
    Availability, Backend, COST_EXTERNAL, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest, tools,
};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub struct Inkscape;

static SOURCES: &[&str] = &["svg", "svgz", "ai", "eps", "ps", "pdf", "emf", "wmf", "cdr", "vsdx", "dxf"];
static TARGETS: &[&str] = &["svg", "png", "pdf", "eps", "ps", "emf", "wmf"];

pub(crate) fn build_args(input: &Path, output: &Path, to: &str, dpi: i64, width: i64) -> Result<Vec<OsString>> {
    if !TARGETS.contains(&to) {
        return Err(Error::Unsupported(format!("Inkscape cannot export {to}")));
    }
    let mut a: Vec<OsString> = Vec::new();
    let mut f = OsString::from("--export-filename=");
    f.push(output.as_os_str());
    a.push(f);
    a.push(format!("--export-type={to}").into());
    if to == "png" {
        if dpi > 0 {
            a.push(format!("--export-dpi={dpi}").into());
        }
        if width > 0 {
            a.push(format!("--export-width={width}").into());
        }
    }
    a.push(input.as_os_str().to_owned());
    Ok(a)
}

impl Backend for Inkscape {
    fn id(&self) -> &'static str {
        "inkscape"
    }
    fn name(&self) -> &'static str {
        "Inkscape"
    }
    fn availability(&self) -> Availability {
        crate::availability("inkscape")
    }

    fn edges(&self) -> Vec<Edge> {
        // Inkscape imports PostScript/EPS by shelling out to Ghostscript via
        // PATH, which the Windows installer doesn't set up; it then "succeeds"
        // with no output. Let the ghostscript backend handle ps/eps → pdf and
        // chain from there instead.
        let sources: Vec<&'static str> = SOURCES.iter().copied().filter(|s| !matches!(*s, "eps" | "ps")).collect();
        crate::matrix(&sources, TARGETS, COST_EXTERNAL)
    }

    fn options(&self, _from: &Format, to: &Format) -> Vec<OptionSpec> {
        if to.id == "png" {
            vec![
                OptionSpec::int("dpi", "Resolution (DPI)", 0, 2400, 96).help("0 = default (96)"),
                OptionSpec::int("width", "Width (px)", 0, 32768, 0).help("0 = from DPI; overrides it when set"),
            ]
        } else {
            Vec::new()
        }
    }

    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        let exe = crate::tool_path("inkscape")?;
        let args =
            build_args(req.input, req.output, req.to.id, req.options.i64_or("dpi", 0), req.options.i64_or("width", 0))?;
        let mut cmd = tools::command(&exe);
        cmd.args(&args);
        ctx.check_cancel()?;
        tools::run("Inkscape", cmd, ctx.cancel_token())?;
        if !req.output.is_file() {
            return Err(Error::tool("Inkscape", "finished but produced no output file"));
        }
        Ok(vec![req.output.to_path_buf()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_known() {
        crate::testutil::assert_edges_known(&Inkscape);
    }

    #[test]
    fn args() {
        let a: Vec<String> = build_args(Path::new("a.svg"), Path::new("o.png"), "png", 300, 0)
            .unwrap()
            .into_iter()
            .map(|x| x.to_string_lossy().into_owned())
            .collect();
        assert_eq!(a[0], "--export-filename=o.png");
        assert!(a.contains(&"--export-type=png".to_string()));
        assert!(a.contains(&"--export-dpi=300".to_string()));
        assert_eq!(a.last().unwrap(), "a.svg");
        let a = build_args(Path::new("a.svg"), Path::new("o.pdf"), "pdf", 300, 5).unwrap();
        assert_eq!(a.len(), 3);
        assert!(build_args(Path::new("a"), Path::new("b"), "mp3", 0, 0).is_err());
    }
}
