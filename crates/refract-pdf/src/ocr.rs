//! OCR: make a scanned PDF searchable. Each page is rendered with Ghostscript, recognised by Tesseract
//! (which writes a one-page PDF with an invisible text layer) and the pages are merged back together.

use crate::ops::{MergeOptions, merge, page_count};
use refract_core::{Ctx, Error, Result, tools};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct OcrOptions {
    /// Tesseract language(s), e.g. `eng` or `deu+eng`.
    pub lang: String,
    /// Render resolution.
    pub dpi: u32,
}

impl Default for OcrOptions {
    fn default() -> Self {
        Self { lang: "eng".into(), dpi: 300 }
    }
}

fn valid_lang(s: &str) -> bool {
    !s.is_empty() && s.split('+').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

fn tool(key: &str, what: &str) -> Result<PathBuf> {
    tools::find(key).ok_or_else(|| {
        let name = tools::info(key).map(|t| t.name).unwrap_or(key);
        Error::tool(name, format!("{name} is needed {what} and is not installed. {}", tools::install_hint(key)))
    })
}

/// Languages the installed Tesseract has data for (`osd` excluded).
pub fn tesseract_langs() -> Result<Vec<String>> {
    let exe = tool("tesseract", "for OCR")?;
    let out = tools::command(&exe)
        .arg("--list-langs")
        .output()
        .map_err(|e| Error::tool("Tesseract", format!("could not start: {e}")))?;
    // Older builds print the list on stderr.
    let text = String::from_utf8_lossy(if out.stdout.is_empty() { &out.stderr } else { &out.stdout }).into_owned();
    Ok(parse_langs(&text))
}

pub(crate) fn parse_langs(text: &str) -> Vec<String> {
    text.lines()
        .skip_while(|l| !l.starts_with("List of"))
        .skip(1)
        .map(str::trim)
        .filter(|l| valid_lang(l) && *l != "osd")
        .map(String::from)
        .collect()
}

/// Ghostscript arguments rendering one page of `input` to a JPEG.
pub(crate) fn render_args(input: &Path, page: u32, dpi: u32, out: &Path) -> Vec<OsString> {
    let mut a: Vec<OsString> =
        ["-dBATCH", "-dNOPAUSE", "-dSAFER", "-dQUIET", "-sDEVICE=jpeg", "-dJPEGQ=90"].iter().map(Into::into).collect();
    a.push(format!("-r{}", dpi.clamp(72, 600)).into());
    for x in ["-dTextAlphaBits=4", "-dGraphicsAlphaBits=4"] {
        a.push(x.into());
    }
    a.push(format!("-dFirstPage={page}").into());
    a.push(format!("-dLastPage={page}").into());
    let mut o = OsString::from("-sOutputFile=");
    o.push(out);
    a.push(o);
    a.push(input.as_os_str().to_owned());
    a
}

/// Tesseract arguments producing `<base>.pdf` from an image.
pub(crate) fn tesseract_args(image: &Path, base: &Path, lang: &str, dpi: u32) -> Vec<OsString> {
    vec![
        image.as_os_str().to_owned(),
        base.as_os_str().to_owned(),
        "-l".into(),
        lang.into(),
        "--dpi".into(),
        dpi.to_string().into(),
        "pdf".into(),
    ]
}

/// Write a searchable copy of `input` to `output`. Returns the number of pages recognised.
pub fn ocr(input: &Path, output: &Path, opts: &OcrOptions, ctx: &Ctx) -> Result<u32> {
    let lang = opts.lang.trim();
    if !valid_lang(lang) {
        return Err(Error::InvalidOption { key: "lang".into(), message: format!("'{lang}' is not a language code") });
    }
    let tess = tool("tesseract", "for OCR")?;
    let gs = tool("gs", "to render pages for OCR")?;
    let pages = page_count(input)?;
    std::fs::create_dir_all(ctx.scratch)?;
    let mut parts: Vec<PathBuf> = Vec::new();
    for n in 1..=pages {
        ctx.check_cancel()?;
        let img = ctx.scratch.join(format!("ocr-{n}.jpg"));
        let mut cmd = tools::command(&gs);
        cmd.args(render_args(input, n, opts.dpi, &img));
        tools::run("Ghostscript", cmd, ctx.cancel_token())?;
        let base = ctx.scratch.join(format!("ocr-{n}"));
        let mut cmd = tools::command(&tess);
        cmd.args(tesseract_args(&img, &base, lang, opts.dpi));
        let r = tools::run("Tesseract", cmd, ctx.cancel_token());
        let _ = std::fs::remove_file(&img);
        r?;
        let pdf = ctx.scratch.join(format!("ocr-{n}.pdf"));
        if !pdf.is_file() {
            return Err(Error::tool("Tesseract", format!("page {n}: finished but produced no output")));
        }
        parts.push(pdf);
        ctx.progress(n as f32 / pages as f32 * 0.95);
    }
    if parts.len() == 1 {
        if let Some(dir) = output.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::copy(&parts[0], output)?;
    } else {
        let noop = |_f: f32| {};
        let sub = Ctx::new(&noop, ctx.cancel_token(), ctx.scratch);
        merge(&parts, output, &MergeOptions::default(), &sub)?;
    }
    for p in parts {
        let _ = std::fs::remove_file(p);
    }
    ctx.progress(1.0);
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lang_list_parsing() {
        let t = "List of available languages in \"C:/x/tessdata/\" (3):\neng\ndeu\nosd\n";
        assert_eq!(parse_langs(t), ["eng", "deu"]);
        assert!(valid_lang("deu+eng") && valid_lang("chi_sim") && !valid_lang("-psm") && !valid_lang("a++b"));
    }

    #[test]
    fn command_lines() {
        let a: Vec<String> = render_args(Path::new("in.pdf"), 3, 300, Path::new("o/p.jpg"))
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert!(a.contains(&"-dFirstPage=3".into()) && a.contains(&"-dLastPage=3".into()));
        assert!(a.contains(&"-sOutputFile=o/p.jpg".into()) && a.contains(&"-r300".into()));
        assert_eq!(a.last().unwrap(), "in.pdf");
        let t = tesseract_args(Path::new("p.jpg"), Path::new("p"), "deu+eng", 300);
        assert_eq!(t.last().unwrap(), "pdf");
    }

    #[test]
    fn rejects_bad_language() {
        let d = tempfile::tempdir().unwrap();
        let noop = |_f: f32| {};
        let c = refract_core::CancelToken::new();
        let ctx = Ctx::new(&noop, &c, d.path());
        let o = OcrOptions { lang: "-x".into(), dpi: 300 };
        assert!(ocr(Path::new("a.pdf"), Path::new("b.pdf"), &o, &ctx).is_err());
    }
}
