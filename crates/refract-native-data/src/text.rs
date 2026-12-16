//! Documents as text: Markdown ↔ HTML ↔ plain text.

use crate::util::{err, escape_html, read_text};
use refract_core::{
    Availability, Backend, COST_LOSSY_PENALTY, COST_NATIVE, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest,
};
use std::path::PathBuf;

pub struct NativeText;

const PLAIN_SOURCES: &[&str] = &["rst", "org", "adoc", "tex", "textile", "mediawiki", "dokuwiki", "man"];

const CSS: &str = "body{font-family:system-ui,-apple-system,'Segoe UI',sans-serif;line-height:1.6;max-width:46rem;margin:2rem auto;padding:0 1rem;color:#222}\
pre{background:#f5f5f5;padding:.8rem;overflow:auto;border-radius:4px}code{background:#f5f5f5;padding:.1rem .3rem;border-radius:3px}pre code{padding:0}\
blockquote{border-left:4px solid #ddd;margin-left:0;padding-left:1rem;color:#555}table{border-collapse:collapse}th,td{border:1px solid #ccc;padding:.3rem .6rem}\
img{max-width:100%}h1,h2{border-bottom:1px solid #eee;padding-bottom:.2rem}";

fn html_doc(title: &str, body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>{CSS}</style>\n</head>\n<body>\n{body}</body>\n</html>\n",
        escape_html(title)
    )
}

pub fn md_to_html_body(md: &str) -> String {
    use pulldown_cmark::{Options, Parser, html};
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_SMART_PUNCTUATION;
    let mut out = String::new();
    html::push_html(&mut out, Parser::new_ext(md, opts));
    out
}

fn first_heading(md: &str) -> String {
    md.lines().find_map(|l| l.strip_prefix("# ")).map(|s| s.trim().to_string()).unwrap_or_else(|| "Document".into())
}

fn html_to_text(html: &str) -> Result<String> {
    html2text::from_read(html.as_bytes(), 100).map_err(err)
}

impl Backend for NativeText {
    fn id(&self) -> &'static str {
        "native-text"
    }
    fn name(&self) -> &'static str {
        "Built-in text documents"
    }
    fn availability(&self) -> Availability {
        Availability::Ready
    }
    fn edges(&self) -> Vec<Edge> {
        let mut v = vec![
            Edge::new("md", "html", COST_NATIVE),
            Edge::new("md", "txt", COST_NATIVE + COST_LOSSY_PENALTY),
            Edge::new("html", "txt", COST_NATIVE + COST_LOSSY_PENALTY),
            Edge::new("html", "md", COST_NATIVE + COST_LOSSY_PENALTY),
            Edge::new("txt", "html", COST_NATIVE),
            Edge::new("txt", "md", COST_NATIVE),
        ];
        for s in PLAIN_SOURCES {
            v.push(Edge::new(s, "txt", COST_NATIVE + COST_LOSSY_PENALTY * 2));
        }
        v
    }
    fn options(&self, _from: &Format, _to: &Format) -> Vec<OptionSpec> {
        Vec::new()
    }
    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        ctx.check_cancel()?;
        let text = read_text(req.input)?;
        let out = match (req.from.id, req.to.id) {
            ("md", "html") => html_doc(&first_heading(&text), &md_to_html_body(&text)),
            ("md", "txt") => html_to_text(&md_to_html_body(&text))?,
            ("html", "txt") => html_to_text(&text)?,
            ("html", "md") => htmd::convert(&text).map_err(err)?,
            ("txt", "html") => html_doc("Document", &format!("<pre>{}</pre>\n", escape_html(&text))),
            ("txt", "md") => text,
            (f, "txt") if PLAIN_SOURCES.contains(&f) => text,
            (f, t) => return Err(Error::Unsupported(format!("native-text cannot convert {f} to {t}"))),
        };
        std::fs::write(req.output, out)?;
        Ok(vec![req.output.to_path_buf()])
    }
}
