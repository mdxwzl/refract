//! Tesseract OCR: images → text, searchable PDF, hOCR HTML.

use refract_core::{
    Availability, Backend, COST_EXTERNAL, COST_LOSSY_PENALTY, Ctx, Edge, Error, Format, OptionSpec, Result,
    StepRequest, tools,
};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub struct Tesseract;

static SOURCES: &[&str] = &["png", "jpg", "tiff", "bmp", "webp"];
static TARGETS: &[&str] = &["txt", "pdf", "html"];

/// Tesseract output config name and the extension it appends.
fn config(to: &str) -> Option<(&'static str, &'static str)> {
    Some(match to {
        "txt" => ("txt", "txt"),
        "pdf" => ("pdf", "pdf"),
        "html" => ("hocr", "hocr"),
        _ => return None,
    })
}

/// Language codes like `eng`, `deu+fra`, `chi_sim`.
pub(crate) fn valid_lang(s: &str) -> bool {
    !s.is_empty() && s.split('+').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// `output_base` is the path without extension (tesseract appends it).
pub(crate) fn build_args(input: &Path, output_base: &Path, to: &str, lang: &str, dpi: i64) -> Result<Vec<OsString>> {
    let (cfg, _) = config(to).ok_or_else(|| Error::Unsupported(format!("Tesseract cannot write {to}")))?;
    if !valid_lang(lang) {
        return Err(Error::InvalidOption { key: "lang".into(), message: format!("'{lang}' is not a language code") });
    }
    let mut a: Vec<OsString> = vec![input.as_os_str().to_owned(), output_base.as_os_str().to_owned()];
    a.push("-l".into());
    a.push(lang.into());
    if dpi > 0 {
        a.push("--dpi".into());
        a.push(dpi.to_string().into());
    }
    a.push(cfg.into());
    Ok(a)
}

impl Backend for Tesseract {
    fn id(&self) -> &'static str {
        "tesseract"
    }
    fn name(&self) -> &'static str {
        "Tesseract OCR"
    }
    fn availability(&self) -> Availability {
        crate::availability("tesseract")
    }

    fn edges(&self) -> Vec<Edge> {
        crate::matrix(SOURCES, TARGETS, COST_EXTERNAL + COST_LOSSY_PENALTY)
    }

    fn options(&self, _from: &Format, _to: &Format) -> Vec<OptionSpec> {
        vec![
            OptionSpec::text("lang", "Language", "eng", "eng").help("Tesseract language code(s), e.g. deu or eng+fra"),
            OptionSpec::int("dpi", "Image DPI", 0, 1200, 0).help("0 = read from the image").advanced(),
        ]
    }

    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        let exe = crate::tool_path("tesseract")?;
        let (_, ext) =
            config(req.to.id).ok_or_else(|| Error::Unsupported(format!("Tesseract cannot write {}", req.to.id)))?;
        let base = ctx.scratch.join("ocr");
        let args = build_args(
            req.input,
            &base,
            req.to.id,
            req.options.str_or("lang", "eng").trim(),
            req.options.i64_or("dpi", 0),
        )?;
        let mut cmd = tools::command(&exe);
        cmd.args(&args);
        ctx.check_cancel()?;
        tools::run("Tesseract", cmd, ctx.cancel_token())?;
        let produced = ctx.scratch.join(format!("ocr.{ext}"));
        if !produced.is_file() {
            return Err(Error::tool("Tesseract", "finished but produced no output file"));
        }
        crate::move_file(&produced, req.output)?;
        Ok(vec![req.output.to_path_buf()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_known() {
        crate::testutil::assert_edges_known(&Tesseract);
    }

    #[test]
    fn args() {
        let a: Vec<String> = build_args(Path::new("a.png"), Path::new("s/ocr"), "html", "eng+fra", 300)
            .unwrap()
            .into_iter()
            .map(|x| x.to_string_lossy().into_owned())
            .collect();
        assert_eq!(a, ["a.png", "s/ocr", "-l", "eng+fra", "--dpi", "300", "hocr"]);
        let a = build_args(Path::new("a.png"), Path::new("o"), "pdf", "eng", 0).unwrap();
        assert_eq!(a.last().unwrap(), "pdf");
        assert!(build_args(Path::new("a"), Path::new("o"), "txt", "-psm", 0).is_err());
        assert!(build_args(Path::new("a"), Path::new("o"), "docx", "eng", 0).is_err());
    }
}
