//! Ghostscript: PostScript/EPS/AI ↔ PDF and PDF page rendering.

use refract_core::{
    Availability, Backend, COST_EXTERNAL, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest, numbered_output,
    tools,
};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub struct Ghostscript;

static RASTER: &[&str] = &["png", "jpg", "tiff"];

fn device(to: &str) -> Option<&'static str> {
    Some(match to {
        "pdf" => "pdfwrite",
        "ps" => "ps2write",
        "eps" => "eps2write",
        "png" => "png16m",
        "jpg" => "jpeg",
        "tiff" => "tiff24nc",
        _ => return None,
    })
}

/// Arguments for one run. `output_pattern` is the `-sOutputFile` value (may contain `%d`).
pub(crate) fn build_args(
    input: &Path,
    output_pattern: &str,
    from: &str,
    to: &str,
    dpi: i64,
    jpeg_quality: i64,
) -> Result<Vec<OsString>> {
    let dev = device(to).ok_or_else(|| Error::Unsupported(format!("Ghostscript cannot write {to}")))?;
    let mut a: Vec<OsString> = ["-dBATCH", "-dNOPAUSE", "-dSAFER", "-dQUIET"].iter().map(Into::into).collect();
    a.push(format!("-sDEVICE={dev}").into());
    if RASTER.contains(&to) {
        a.push(format!("-r{}", dpi.clamp(10, 1200)).into());
        a.push("-dTextAlphaBits=4".into());
        a.push("-dGraphicsAlphaBits=4".into());
        if to == "jpg" {
            a.push(format!("-dJPEGQ={}", jpeg_quality.clamp(1, 100)).into());
        }
    }
    if from == "eps" {
        a.push("-dEPSCrop".into());
    }
    a.push(format!("-sOutputFile={output_pattern}").into());
    a.push(input.as_os_str().to_owned());
    Ok(a)
}

impl Backend for Ghostscript {
    fn id(&self) -> &'static str {
        "ghostscript"
    }
    fn name(&self) -> &'static str {
        "Ghostscript"
    }
    fn availability(&self) -> Availability {
        crate::availability("gs")
    }

    fn edges(&self) -> Vec<Edge> {
        let mut v = Vec::new();
        for f in ["ps", "eps", "ai"] {
            v.push(Edge::new(f, "pdf", COST_EXTERNAL));
        }
        v.push(Edge::new("pdf", "ps", COST_EXTERNAL));
        v.push(Edge::new("pdf", "eps", COST_EXTERNAL));
        // Rasterising: slightly dearer than the native renderers so those win when present.
        for f in ["pdf", "ps", "eps", "ai"] {
            for t in RASTER {
                v.push(Edge::new(f, t, COST_EXTERNAL + 5).multi());
            }
        }
        v
    }

    fn options(&self, _from: &Format, to: &Format) -> Vec<OptionSpec> {
        let mut v = Vec::new();
        if RASTER.contains(&to.id) {
            v.push(OptionSpec::int("dpi", "Resolution (DPI)", 10, 1200, 150));
            if to.id == "jpg" {
                v.push(OptionSpec::int("quality", "Quality", 1, 100, 90));
            }
        }
        v
    }

    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        let exe = crate::tool_path("gs")?;
        ctx.check_cancel()?;
        let to = req.to.id;
        if !RASTER.contains(&to) {
            let args = build_args(req.input, &req.output.to_string_lossy(), req.from.id, to, 0, 0)?;
            let mut cmd = tools::command(&exe);
            cmd.args(&args);
            tools::run("Ghostscript", cmd, ctx.cancel_token())?;
            return Ok(vec![req.output.to_path_buf()]);
        }
        let pages = ctx.scratch.join("pages");
        std::fs::create_dir_all(&pages)?;
        let ext = req.to.primary_ext();
        let pattern = pages.join(format!("p-%d.{ext}"));
        let args = build_args(
            req.input,
            &pattern.to_string_lossy(),
            req.from.id,
            to,
            req.options.i64_or("dpi", 150),
            req.options.i64_or("quality", 90),
        )?;
        let mut cmd = tools::command(&exe);
        cmd.args(&args);
        tools::run("Ghostscript", cmd, ctx.cancel_token())?;

        let mut found: Vec<(usize, PathBuf)> = Vec::new();
        for e in std::fs::read_dir(&pages)?.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some(n) = name.strip_prefix("p-").and_then(|r| r.split('.').next()).and_then(|n| n.parse().ok()) {
                found.push((n, e.path()));
            }
        }
        found.sort();
        if found.is_empty() {
            return Err(Error::tool("Ghostscript", "no pages were rendered"));
        }
        let mut outs = Vec::new();
        if found.len() == 1 {
            crate::move_file(&found[0].1, req.output)?;
            outs.push(req.output.to_path_buf());
        } else {
            for (i, (_, p)) in found.iter().enumerate() {
                let dst = numbered_output(req.output, i + 1);
                crate::move_file(p, &dst)?;
                outs.push(dst);
            }
        }
        Ok(outs)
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
        crate::testutil::assert_edges_known(&Ghostscript);
    }

    #[test]
    fn pdf_to_png() {
        let a = s(build_args(Path::new("in.pdf"), "o/p-%d.png", "pdf", "png", 300, 90).unwrap());
        assert!(a.contains(&"-sDEVICE=png16m".to_string()));
        assert!(a.contains(&"-r300".to_string()));
        assert!(a.contains(&"-sOutputFile=o/p-%d.png".to_string()));
        assert!(a.contains(&"-dSAFER".to_string()));
        assert_eq!(a.last().unwrap(), "in.pdf");
    }

    #[test]
    fn eps_to_pdf_and_jpg() {
        let a = s(build_args(Path::new("a.eps"), "o.pdf", "eps", "pdf", 0, 0).unwrap());
        assert!(a.contains(&"-sDEVICE=pdfwrite".to_string()));
        assert!(a.contains(&"-dEPSCrop".to_string()));
        assert!(!a.iter().any(|x| x.starts_with("-r")));
        let a = s(build_args(Path::new("a.pdf"), "o", "pdf", "jpg", 72, 80).unwrap());
        assert!(a.contains(&"-dJPEGQ=80".to_string()));
        assert!(build_args(Path::new("a"), "o", "pdf", "mp3", 1, 1).is_err());
    }
}
