//! `refract sites [QUERY]` and `refract sites --check <URL>`.

use anyhow::Result;
use refract_core::{CancelToken, Error};
use refract_external::sites::{self, Site};
use serde_json::json;

use crate::cli::SitesArgs;
use crate::ui::{self, bold, dim, green, red, yellow};

/// Returns the exit code (`--check`: 0 supported, 1 not supported; 3 when yt-dlp is missing).
pub fn run(args: &SitesArgs, cancel: &CancelToken) -> Result<i32> {
    if let Some(url) = &args.check {
        return check(url, args.json, cancel);
    }
    let all = match sites::supported_sites() {
        Ok(s) => s,
        Err(e) => return Ok(fail(&e)),
    };
    let query = args.query.as_deref().unwrap_or("").trim();
    let hits: Vec<&Site> = sites::filter_sites(&all, query);
    if args.json {
        println!("{}", serde_json::to_string_pretty(&hits)?);
        return Ok(i32::from(hits.is_empty() && !query.is_empty()));
    }
    if hits.is_empty() {
        println!("No supported site matches '{query}' ({} sites in total).", all.len());
        println!("{}", dim("Try a shorter name, or `refract sites --check <URL>` with a full link."));
        return Ok(1);
    }
    if query.is_empty() {
        println!("{} sites supported for downloads\n", bold(all.len()));
    } else {
        println!("{} of {} sites match '{}'\n", bold(hits.len()), all.len(), query);
    }
    let names: Vec<String> = hits.iter().map(|s| s.name.clone()).collect();
    print!("{}", columns(&names, ui::term_width()));
    Ok(0)
}

fn check(url: &str, json: bool, cancel: &CancelToken) -> Result<i32> {
    let r = match sites::check_url(url, cancel) {
        Ok(r) => r,
        Err(Error::Cancelled) => return Ok(130),
        Err(e @ (Error::ToolMissing { .. } | Error::Tool { .. })) if is_missing(&e) => return Ok(fail(&e)),
        Err(e) => return Err(e.into()),
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&json!({"url": url, "check": r}))?);
    } else if r.supported {
        let via = match &r.site {
            Some(s) => format!("site: {s}"),
            None => "recognised by yt-dlp".into(),
        };
        println!("{} supported ({})", green("✓"), via);
        if let Some(d) = r.detail.as_deref().filter(|_| r.site.is_none()) {
            println!("  {}", dim(d));
        }
    } else {
        println!("{} not supported by yt-dlp", red("✗"));
        if let Some(d) = r.detail.as_deref() {
            println!("  {}", dim(d));
        }
        println!("  {}", yellow("Direct links to video/audio files can still be converted with `refract convert`."));
    }
    Ok(i32::from(!r.supported))
}

fn is_missing(e: &Error) -> bool {
    matches!(e, Error::ToolMissing { .. })
        || matches!(e, Error::Tool { message, .. } if message.contains("is not installed"))
}

fn fail(e: &Error) -> i32 {
    eprintln!("{} {e}", ui::err_label());
    if is_missing(e) { 3 } else { 1 }
}

/// Lay names out in aligned columns that fit `width`.
fn columns(names: &[String], width: usize) -> String {
    // Very long names are shortened so the list keeps several columns.
    let names: Vec<String> =
        names
            .iter()
            .map(|n| {
                if n.chars().count() > 22 {
                    format!("{}…", n.chars().take(21).collect::<String>())
                } else {
                    n.clone()
                }
            })
            .collect();
    let longest = names.iter().map(|n| n.chars().count()).max().unwrap_or(1);
    let col = (longest + 2).min(width.saturating_sub(2).max(10));
    let per_row = ((width.saturating_sub(2)) / col).max(1);
    let rows = names.len().div_ceil(per_row);
    let mut out = String::new();
    // Fill down the columns so the list reads alphabetically top to bottom.
    for r in 0..rows {
        out.push_str("  ");
        let mut line = String::new();
        for c in 0..per_row {
            if let Some(n) = names.get(c * rows + r) {
                line.push_str(&ui::pad(n, col));
            }
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_fit_and_keep_order() {
        let names: Vec<String> = (1..=7).map(|i| format!("site{i}")).collect();
        let out = columns(&names, 30);
        assert!(out.lines().all(|l| l.chars().count() <= 30));
        assert!(out.contains("site1") && out.contains("site7"));
        let first = out.lines().next().unwrap();
        assert!(first.trim_start().starts_with("site1"));
    }
}
