//! Calibre (`ebook-convert`): ebooks and comics.

use refract_core::{
    Availability, Backend, COST_HEAVY, COST_LOSSY_PENALTY, Ctx, Edge, Error, Result, StepRequest, tools,
};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub struct Calibre;

static INPUTS: &[&str] = &[
    "epub", "mobi", "azw3", "fb2", "lit", "pdb", "lrf", "snb", "tcr", "htmlz", "txtz", "cbz", "cbr", "cb7", "cbt",
    "docx", "odt", "rtf", "txt", "html", "md", "pdf",
];
static OUTPUTS: &[&str] = &[
    "epub", "mobi", "azw3", "fb2", "lit", "pdb", "lrf", "snb", "tcr", "htmlz", "txtz", "docx", "rtf", "txt", "md",
    "pdf",
];

/// Extension calibre should see for an output format.
fn out_ext(to: &str) -> &str {
    if to == "md" { "txt" } else { to }
}

pub(crate) fn build_args(input: &Path, output: &Path, to: &str) -> Vec<OsString> {
    let mut a: Vec<OsString> = vec![input.as_os_str().to_owned(), output.as_os_str().to_owned()];
    if to == "md" {
        a.push("--txt-output-formatting=markdown".into());
    }
    a
}

impl Backend for Calibre {
    fn id(&self) -> &'static str {
        "calibre"
    }
    fn name(&self) -> &'static str {
        "Calibre"
    }
    fn availability(&self) -> Availability {
        crate::availability("ebook-convert")
    }

    fn edges(&self) -> Vec<Edge> {
        let mut v = Vec::new();
        for f in INPUTS {
            for t in OUTPUTS {
                if f == t {
                    continue;
                }
                let lossy = *f == "pdf" || matches!(*t, "txt" | "md");
                v.push(Edge::new(f, t, COST_HEAVY + if lossy { COST_LOSSY_PENALTY } else { 0 }));
            }
        }
        v
    }

    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        let exe = crate::tool_path("ebook-convert")?;
        // ebook-convert picks formats from extensions, so give it files with the right ones.
        let in_ext = req.input.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let input = if req.from.extensions.contains(&in_ext.as_str()) {
            req.input.to_path_buf()
        } else {
            let p = ctx.scratch.join(format!("in.{}", req.from.primary_ext()));
            std::fs::copy(req.input, &p)?;
            p
        };
        let tmp_out = ctx.scratch.join(format!("out.{}", out_ext(req.to.id)));
        let args = build_args(&input, &tmp_out, req.to.id);
        let mut cmd = tools::command(&exe);
        cmd.args(&args);
        ctx.check_cancel()?;
        tools::run("Calibre", cmd, ctx.cancel_token())?;
        if !tmp_out.is_file() {
            return Err(Error::tool("Calibre", "finished but produced no output file"));
        }
        crate::move_file(&tmp_out, req.output)?;
        Ok(vec![req.output.to_path_buf()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_known() {
        crate::testutil::assert_edges_known(&Calibre);
    }

    #[test]
    fn args() {
        let a = build_args(Path::new("a.epub"), Path::new("o.mobi"), "mobi");
        assert_eq!(a.len(), 2);
        let a = build_args(Path::new("a.epub"), Path::new("o.txt"), "md");
        assert_eq!(a[2], "--txt-output-formatting=markdown");
        assert_eq!(out_ext("md"), "txt");
    }
}
