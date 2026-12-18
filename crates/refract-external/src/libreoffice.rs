//! `LibreOffice` (`soffice --headless --convert-to`): office documents, spreadsheets, presentations, drawings.

use refract_core::{
    Availability, Backend, COST_HEAVY, COST_LOSSY_PENALTY, Ctx, Edge, Error, Result, StepRequest, tools,
};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub struct LibreOffice;

/// Which `LibreOffice` application opens the input.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Domain {
    Writer,
    Calc,
    Impress,
    Draw,
}

static WRITER_SRC: &[&str] = &["docx", "doc", "odt", "rtf", "txt", "html", "wpd", "pages", "abw", "fodt"];
static CALC_SRC: &[&str] = &["xlsx", "xls", "xlsb", "ods", "csv", "numbers"];
static IMPRESS_SRC: &[&str] = &["pptx", "ppt", "ppsx", "odp", "key"];
static DRAW_SRC: &[&str] = &["vsdx", "odg", "cdr"];

fn domain_of(from: &str) -> Option<Domain> {
    if WRITER_SRC.contains(&from) {
        Some(Domain::Writer)
    } else if CALC_SRC.contains(&from) {
        Some(Domain::Calc)
    } else if IMPRESS_SRC.contains(&from) {
        Some(Domain::Impress)
    } else if DRAW_SRC.contains(&from) || from == "pdf" {
        Some(Domain::Draw)
    } else {
        None
    }
}

/// `(target id, --convert-to value, lossy)` for a domain.
fn targets(d: Domain) -> &'static [(&'static str, &'static str, bool)] {
    match d {
        Domain::Writer => &[
            ("pdf", "pdf:writer_pdf_Export", false),
            ("docx", "docx:MS Word 2007 XML", false),
            ("doc", "doc:MS Word 97", false),
            ("odt", "odt:writer8", false),
            ("rtf", "rtf:Rich Text Format", false),
            ("txt", "txt:Text (encoded):UTF8", true),
            ("html", "html:HTML (StarWriter)", false),
            ("epub", "epub:writer_EPUB_Export", false),
        ],
        Domain::Calc => &[
            ("pdf", "pdf:calc_pdf_Export", false),
            ("xlsx", "xlsx:Calc MS Excel 2007 XML", false),
            ("xls", "xls:MS Excel 97", false),
            ("ods", "ods:calc8", false),
            ("csv", "csv:Text - txt - csv (StarCalc):44,34,76", true),
            ("html", "html:HTML (StarCalc)", false),
        ],
        Domain::Impress => &[
            ("pdf", "pdf:impress_pdf_Export", false),
            ("pptx", "pptx:Impress MS PowerPoint 2007 XML", false),
            ("ppt", "ppt:MS PowerPoint 97", false),
            ("odp", "odp:impress8", false),
            ("png", "png:impress_png_Export", true),
        ],
        Domain::Draw => &[
            ("pdf", "pdf:draw_pdf_Export", false),
            ("png", "png:draw_png_Export", true),
            ("svg", "svg:draw_svg_Export", false),
            ("odg", "odg:draw8", false),
        ],
    }
}

fn filter_for(from: &str, to: &str) -> Option<(&'static str, bool)> {
    let d = domain_of(from)?;
    targets(d).iter().find(|t| t.0 == to).map(|t| (t.1, t.2))
}

/// Input filter forced for some sources (HTML must open in Writer, not Writer/Web; PDF imports into Draw).
fn infilter_for(from: &str) -> Option<&'static str> {
    match from {
        "html" => Some("HTML (StarWriter)"),
        "pdf" => Some("draw_pdf_import"),
        _ => None,
    }
}

/// `file:///C:/dir/x` (Windows) or `file:///dir/x` (Unix) with percent-encoding.
pub(crate) fn path_to_file_url(p: &Path) -> String {
    let mut s = p.to_string_lossy().replace('\\', "/");
    if let Some(rest) = s.strip_prefix("//?/") {
        s = rest.to_string();
    }
    let mut out = String::from("file://");
    if !s.starts_with('/') {
        out.push('/');
    }
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub(crate) fn build_args(input: &Path, outdir: &Path, profile: &Path, from: &str, to: &str) -> Result<Vec<OsString>> {
    let (filter, _) =
        filter_for(from, to).ok_or_else(|| Error::Unsupported(format!("LibreOffice cannot convert {from} to {to}")))?;
    let mut a: Vec<OsString> = vec![
        "--headless".into(),
        "--norestore".into(),
        "--nolockcheck".into(),
        "--nodefault".into(),
        "--nologo".into(),
        format!("-env:UserInstallation={}", path_to_file_url(profile)).into(),
    ];
    if let Some(f) = infilter_for(from) {
        a.push(format!("--infilter={f}").into());
    }
    a.push("--convert-to".into());
    a.push(filter.into());
    a.push("--outdir".into());
    a.push(outdir.as_os_str().to_owned());
    a.push(input.as_os_str().to_owned());
    Ok(a)
}

impl Backend for LibreOffice {
    fn id(&self) -> &'static str {
        "libreoffice"
    }
    fn name(&self) -> &'static str {
        "LibreOffice"
    }
    fn availability(&self) -> Availability {
        crate::availability("soffice")
    }

    fn edges(&self) -> Vec<Edge> {
        let mut v = Vec::new();
        let groups: [(&[&'static str], Domain); 4] = [
            (WRITER_SRC, Domain::Writer),
            (CALC_SRC, Domain::Calc),
            (IMPRESS_SRC, Domain::Impress),
            (DRAW_SRC, Domain::Draw),
        ];
        for (srcs, d) in groups {
            for f in srcs {
                for (t, _, lossy) in targets(d) {
                    if f != t {
                        v.push(Edge::new(f, t, COST_HEAVY + if *lossy { COST_LOSSY_PENALTY } else { 0 }));
                    }
                }
            }
        }
        // PDF import into Draw: imprecise, so expensive.
        v.push(Edge::new("pdf", "odg", COST_HEAVY + COST_LOSSY_PENALTY * 2));
        v
    }

    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        let exe = crate::tool_path("soffice")?;
        let outdir = ctx.scratch.join("lo-out");
        let profile = ctx.scratch.join("lo-profile");
        std::fs::create_dir_all(&outdir)?;
        std::fs::create_dir_all(&profile)?;
        let args = build_args(req.input, &outdir, &profile, req.from.id, req.to.id)?;
        let mut cmd = tools::command(&exe);
        cmd.args(&args);
        ctx.check_cancel()?;
        ctx.progress(0.05);
        tools::run("LibreOffice", cmd, ctx.cancel_token())?;
        // The output name is derived from the input stem; take whatever was produced.
        let want_ext = req.to.primary_ext();
        let mut found: Option<PathBuf> = None;
        for e in std::fs::read_dir(&outdir)?.flatten() {
            let p = e.path();
            if p.is_file() {
                let ext_ok = p.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case(want_ext));
                if found.is_none() || ext_ok {
                    found = Some(p);
                }
            }
        }
        let found = found.ok_or_else(|| Error::tool("LibreOffice", "finished but produced no output file"))?;
        crate::move_file(&found, req.output)?;
        Ok(vec![req.output.to_path_buf()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_known() {
        crate::testutil::assert_edges_known(&LibreOffice);
    }

    #[test]
    fn file_urls() {
        assert_eq!(path_to_file_url(Path::new("C:\\Users\\a b\\lo")), "file:///C:/Users/a%20b/lo");
        assert_eq!(path_to_file_url(Path::new("\\\\?\\C:\\x")), "file:///C:/x");
        assert_eq!(path_to_file_url(Path::new("/tmp/x")), "file:///tmp/x");
    }

    #[test]
    fn docx_to_pdf_args() {
        let a: Vec<String> = build_args(Path::new("in.docx"), Path::new("out"), Path::new("prof"), "docx", "pdf")
            .unwrap()
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        assert!(a.contains(&"--headless".to_string()));
        let i = a.iter().position(|x| x == "--convert-to").unwrap();
        assert_eq!(a[i + 1], "pdf:writer_pdf_Export");
        assert!(a.iter().any(|x| x.starts_with("-env:UserInstallation=file:///")));
        assert_eq!(a.last().unwrap(), "in.docx");
    }

    #[test]
    fn filters() {
        assert_eq!(filter_for("xlsx", "csv").unwrap().0, "csv:Text - txt - csv (StarCalc):44,34,76");
        assert_eq!(filter_for("pptx", "png").unwrap().0, "png:impress_png_Export");
        assert!(filter_for("docx", "xlsx").is_none());
        let a = build_args(Path::new("a.html"), Path::new("o"), Path::new("p"), "html", "docx").unwrap();
        assert!(a.iter().any(|x| x == "--infilter=HTML (StarWriter)"));
        let a = build_args(Path::new("a.pdf"), Path::new("o"), Path::new("p"), "pdf", "odg").unwrap();
        assert!(a.iter().any(|x| x == "--infilter=draw_pdf_import"));
        assert!(build_args(Path::new("a"), Path::new("o"), Path::new("p"), "docx", "mp3").is_err());
    }
}
