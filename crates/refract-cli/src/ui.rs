//! Small presentation helpers (colors, tables, durations).

use console::{Alignment, measure_text_width, pad_str, style};
use std::fmt::Display;
use std::time::Duration;

pub fn green(s: impl Display) -> String {
    style(s).green().to_string()
}
pub fn red(s: impl Display) -> String {
    style(s).red().to_string()
}
pub fn yellow(s: impl Display) -> String {
    style(s).yellow().to_string()
}
pub fn dim(s: impl Display) -> String {
    style(s).dim().to_string()
}
pub fn bold(s: impl Display) -> String {
    style(s).bold().to_string()
}
pub fn cyan(s: impl Display) -> String {
    style(s).cyan().to_string()
}

pub fn err_label() -> String {
    style("error:").red().bold().for_stderr().to_string()
}

pub fn warn_label() -> String {
    style("warning:").yellow().bold().for_stderr().to_string()
}

/// Pad (ANSI-aware) to `w` columns.
pub fn pad(s: &str, w: usize) -> String {
    pad_str(s, w, Alignment::Left, None).to_string()
}

/// Print rows as aligned columns; the last column is not padded.
pub fn table(rows: &[Vec<String>], indent: usize) -> String {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut widths = vec![0; cols];
    for r in rows {
        for (i, c) in r.iter().enumerate() {
            widths[i] = widths[i].max(measure_text_width(c));
        }
    }
    let mut out = String::new();
    for r in rows {
        out.push_str(&" ".repeat(indent));
        for (i, c) in r.iter().enumerate() {
            if i + 1 == r.len() {
                out.push_str(c);
            } else {
                out.push_str(&pad(c, widths[i]));
                out.push_str("  ");
            }
        }
        out.push('\n');
    }
    out
}

pub fn secs(d: Duration) -> String {
    let s = d.as_secs_f64();
    if s < 1.0 { format!("{}ms", d.as_millis()) } else { format!("{s:.1}s") }
}

pub fn human_size(bytes: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{bytes} B") } else { format!("{v:.1} {}", U[i]) }
}

/// Wrap `items` (already styled, with visible widths) into lines of at most `width` columns.
pub fn wrap_items(items: &[String], indent: usize, width: usize) -> String {
    let mut out = String::new();
    let mut col = 0;
    for it in items {
        let w = measure_text_width(it);
        if col == 0 {
            out.push_str(&" ".repeat(indent));
            col = indent;
        } else if col + 1 + w > width {
            out.push('\n');
            out.push_str(&" ".repeat(indent));
            col = indent;
        } else {
            out.push(' ');
            col += 1;
        }
        out.push_str(it);
        col += w;
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

pub fn term_width() -> usize {
    console::Term::stdout().size().1.clamp(60, 140) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(human_size(10), "10 B");
        assert_eq!(human_size(1536), "1.5 KB");
    }

    #[test]
    fn tables_align() {
        let t = table(&[vec!["a".into(), "x".into()], vec!["abc".into(), "y".into()]], 2);
        assert_eq!(t, "  a    x\n  abc  y\n");
    }
}
