//! Pandoc: markup and document formats.

use refract_core::{
    Availability, Backend, COST_EXTERNAL, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest, tools,
};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub struct Pandoc;

/// `(format id, pandoc reader name)`.
static READERS: &[(&str, &str)] = &[
    ("md", "markdown"),
    ("html", "html"),
    ("docx", "docx"),
    ("odt", "odt"),
    ("rst", "rst"),
    ("tex", "latex"),
    ("org", "org"),
    ("textile", "textile"),
    ("mediawiki", "mediawiki"),
    ("dokuwiki", "dokuwiki"),
    ("ipynb", "ipynb"),
    ("docbook", "docbook"),
    ("epub", "epub"),
    ("fb2", "fb2"),
    ("rtf", "rtf"),
    ("csv", "csv"),
    ("tsv", "tsv"),
    ("man", "man"),
];

/// `(format id, pandoc writer name, binary container, standalone-capable)`.
static WRITERS: &[(&str, &str, bool, bool)] = &[
    ("md", "markdown", false, false),
    ("html", "html5", false, true),
    ("docx", "docx", true, false),
    ("odt", "odt", true, false),
    ("rst", "rst", false, false),
    ("tex", "latex", false, true),
    ("org", "org", false, false),
    ("adoc", "asciidoc", false, false),
    ("textile", "textile", false, false),
    ("mediawiki", "mediawiki", false, false),
    ("dokuwiki", "dokuwiki", false, false),
    ("ipynb", "ipynb", false, false),
    ("docbook", "docbook5", false, true),
    ("epub", "epub3", true, false),
    ("fb2", "fb2", false, false),
    ("rtf", "rtf", false, true),
    ("txt", "plain", false, false),
    ("man", "man", false, true),
    ("pptx", "pptx", true, false),
];

/// Sources that make sense for slide decks.
static PPTX_SRC: &[&str] = &["md", "html", "rst", "org", "tex", "docx", "odt", "textile", "mediawiki", "ipynb"];
/// Zipped containers whose images should be unpacked when going to a text format.
static MEDIA_SRC: &[&str] = &["docx", "odt", "epub", "fb2"];
static TEXT_TARGETS: &[&str] = &["md", "rst", "org", "adoc", "textile", "mediawiki", "dokuwiki", "txt"];

fn reader(id: &str) -> Option<&'static str> {
    READERS.iter().find(|r| r.0 == id).map(|r| r.1)
}
fn writer(id: &str) -> Option<&'static (&'static str, &'static str, bool, bool)> {
    WRITERS.iter().find(|w| w.0 == id)
}

pub(crate) fn build_args(
    input: &Path,
    output: &Path,
    from: &str,
    to: &str,
    standalone: bool,
    toc: bool,
    media_dir: &Path,
) -> Result<Vec<OsString>> {
    let r = reader(from).ok_or_else(|| Error::Unsupported(format!("Pandoc cannot read {from}")))?;
    let w = writer(to).ok_or_else(|| Error::Unsupported(format!("Pandoc cannot write {to}")))?;
    let mut a: Vec<OsString> = vec![format!("--from={r}").into(), format!("--to={}", w.1).into()];
    if standalone && w.3 {
        a.push("--standalone".into());
    }
    if toc {
        a.push("--toc".into());
    }
    if MEDIA_SRC.contains(&from) && TEXT_TARGETS.contains(&to) {
        let mut m = OsString::from("--extract-media=");
        m.push(media_dir.as_os_str());
        a.push(m);
    }
    if from == "csv" || from == "tsv" {
        a.push("--wrap=none".into());
    }
    a.push("-o".into());
    a.push(output.as_os_str().to_owned());
    a.push(input.as_os_str().to_owned());
    Ok(a)
}

impl Backend for Pandoc {
    fn id(&self) -> &'static str {
        "pandoc"
    }
    fn name(&self) -> &'static str {
        "Pandoc"
    }
    fn availability(&self) -> Availability {
        crate::availability("pandoc")
    }

    fn edges(&self) -> Vec<Edge> {
        let mut v = Vec::new();
        for (f, _) in READERS {
            for (t, ..) in WRITERS {
                if f == t || (*t == "pptx" && !PPTX_SRC.contains(f)) {
                    continue;
                }
                v.push(Edge::new(f, t, COST_EXTERNAL));
            }
        }
        v
    }

    fn options(&self, _from: &Format, to: &Format) -> Vec<OptionSpec> {
        let mut v = Vec::new();
        if writer(to.id).is_some_and(|w| w.3) {
            v.push(OptionSpec::bool("standalone", "Standalone document", true).help("Include header / full page"));
        }
        v.push(OptionSpec::bool("toc", "Table of contents", false));
        v
    }

    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        let exe = crate::tool_path("pandoc")?;
        let media = ctx.scratch.join("media");
        let args = build_args(
            req.input,
            req.output,
            req.from.id,
            req.to.id,
            req.options.bool_or("standalone", true),
            req.options.bool_or("toc", false),
            &media,
        )?;
        let mut cmd = tools::command(&exe);
        cmd.args(&args);
        ctx.check_cancel()?;
        tools::run("Pandoc", cmd, ctx.cancel_token())?;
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
        crate::testutil::assert_edges_known(&Pandoc);
    }

    #[test]
    fn md_to_html() {
        let a =
            s(build_args(Path::new("a.md"), Path::new("a.html"), "md", "html", true, true, Path::new("m")).unwrap());
        assert_eq!(&a[..2], ["--from=markdown", "--to=html5"]);
        assert!(a.contains(&"--standalone".to_string()));
        assert!(a.contains(&"--toc".to_string()));
        assert_eq!(a[a.len() - 3], "-o");
        assert_eq!(a.last().unwrap(), "a.md");
    }

    #[test]
    fn docx_to_md_extracts_media() {
        let a =
            s(build_args(Path::new("a.docx"), Path::new("a.md"), "docx", "md", true, false, Path::new("m")).unwrap());
        assert!(a.iter().any(|x| x == "--extract-media=m"));
        assert!(!a.contains(&"--standalone".to_string()));
        let a =
            s(build_args(Path::new("a.docx"), Path::new("a.html"), "docx", "html", false, false, Path::new("m"))
                .unwrap());
        assert!(!a.iter().any(|x| x.starts_with("--extract-media")));
        assert!(!a.contains(&"--standalone".to_string()));
    }

    #[test]
    fn unsupported() {
        assert!(build_args(Path::new("a"), Path::new("b"), "pptx", "md", true, false, Path::new("m")).is_err());
        assert!(build_args(Path::new("a"), Path::new("b"), "md", "csv", true, false, Path::new("m")).is_err());
    }

    #[test]
    fn pptx_only_from_some() {
        let e = Pandoc.edges();
        assert!(e.iter().any(|e| e.from == "md" && e.to == "pptx"));
        assert!(!e.iter().any(|e| e.from == "csv" && e.to == "pptx"));
    }
}
