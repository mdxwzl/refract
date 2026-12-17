//! Output file name patterns: `{date}_{name}_{n:3}` and friends.
//!
//! Tokens: `{name}` (source stem), `{ext}` (source extension), `{n}` / `{n:3}` (counter in the batch, optionally
//! zero-padded), `{date}` (today, `YYYY-MM-DD`), `{time}` (`HH-MM-SS`), `{created}` (the source file's date),
//! `{width}` / `{height}` (pixels, empty when unknown) and `{format}` (target format). Anything else is kept
//! as typed. The result is made safe for file systems; an empty pattern means "use the default name".

use crate::engine::source_stem;
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime};
use std::path::{Path, PathBuf};

/// The tokens offered by the UI, in display order: `(token, description)`.
pub const TOKENS: &[(&str, &str)] = &[
    ("{name}", "original file name"),
    ("{n}", "counter (1, 2, 3; {n:3} pads to 001)"),
    ("{date}", "today, YYYY-MM-DD"),
    ("{time}", "now, HH-MM-SS"),
    ("{created}", "date of the original file"),
    ("{width}", "width in pixels"),
    ("{height}", "height in pixels"),
    ("{format}", "target format"),
    ("{ext}", "original extension"),
];

/// What the tokens expand to.
#[derive(Debug, Clone)]
pub struct NameParts<'a> {
    pub input: &'a Path,
    /// 1-based position in this batch.
    pub n: usize,
    /// Target format (extension, e.g. `webp`).
    pub format: &'a str,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// Whether a pattern needs the picture size (so callers only probe files when it matters).
pub fn uses_dimensions(pattern: &str) -> bool {
    pattern.contains("{width}") || pattern.contains("{height}")
}

/// Replace characters that are not allowed in file names, drop trailing dots/spaces, avoid Windows device names.
pub fn sanitize(name: &str) -> String {
    let mut s: String =
        name.chars()
            .map(|c| {
                if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                    '_'
                } else {
                    c
                }
            })
            .collect();
    s = s.trim().trim_end_matches(['.', ' ']).to_string();
    let upper = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((upper.len() == 4)
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.ends_with(|c: char| c.is_ascii_digit()));
    if reserved {
        s.push('_');
    }
    s
}

/// Expand `pattern` (without extension) for one file. `now` is the current local time, `created` the source
/// file's date. Returns the sanitized stem; empty when the pattern is empty or expands to nothing.
pub fn expand_with(pattern: &str, p: &NameParts, now: NaiveDateTime, created: Option<NaiveDate>) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let token = &after[..close];
        match expand_token(token, p, now, created) {
            Some(v) => out.push_str(&v),
            None => {
                out.push('{');
                out.push_str(token);
                out.push('}');
            }
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    sanitize(&out)
}

fn expand_token(token: &str, p: &NameParts, now: NaiveDateTime, created: Option<NaiveDate>) -> Option<String> {
    let (key, arg) = match token.split_once(':') {
        Some((k, a)) => (k, Some(a)),
        None => (token, None),
    };
    Some(match key {
        "name" => source_stem(p.input),
        "ext" => p.input.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default(),
        "n" => {
            let width = arg.and_then(|a| a.parse::<usize>().ok()).unwrap_or(0).min(12);
            format!("{:0width$}", p.n)
        }
        "date" => now.format("%Y-%m-%d").to_string(),
        "time" => now.format("%H-%M-%S").to_string(),
        "created" => created.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default(),
        "width" => p.width.map(|w| w.to_string()).unwrap_or_default(),
        "height" => p.height.map(|h| h.to_string()).unwrap_or_default(),
        "format" => p.format.to_string(),
        _ => return None,
    })
}

fn file_date(path: &Path) -> Option<NaiveDate> {
    let m = std::fs::metadata(path).ok()?;
    let t = m.created().or_else(|_| m.modified()).ok()?;
    Some(DateTime::<Local>::from(t).date_naive())
}

/// [`expand_with`] using the real clock and the source file's date.
pub fn expand(pattern: &str, p: &NameParts) -> String {
    expand_with(pattern, p, Local::now().naive_local(), file_date(p.input))
}

/// `<dir or input's folder>/<expanded pattern>.<ext>`. An empty pattern (or one that expands to nothing) falls back
/// to the source stem. Not made unique: reserve or call [`crate::unique_path`] afterwards.
pub fn named_output(input: &Path, ext: &str, dir: Option<&Path>, pattern: &str, p: &NameParts) -> PathBuf {
    let dir = dir.map(Path::to_path_buf).unwrap_or_else(|| input.parent().map(Path::to_path_buf).unwrap_or_default());
    let mut stem = if pattern.trim().is_empty() { String::new() } else { expand(pattern, p) };
    if stem.is_empty() {
        stem = source_stem(input);
    }
    dir.join(format!("{stem}.{ext}"))
}

/// Live example for the settings UI, e.g. `photo.jpg` becomes `2024-05-01_photo.webp` with a fixed clock.
pub fn example(
    pattern: &str,
    source_name: &str,
    format: &str,
    now: NaiveDateTime,
    created: Option<NaiveDate>,
) -> String {
    let input = Path::new(source_name);
    let parts = NameParts { input, n: 1, format, width: Some(1920), height: Some(1080) };
    let mut stem = expand_with(pattern, &parts, now, created);
    if stem.is_empty() {
        stem = source_stem(input);
    }
    format!("{stem}.{format}")
}

/// [`example`] with the real clock (the "original file" date is today as well).
pub fn example_now(pattern: &str, source_name: &str, format: &str) -> String {
    let now = Local::now().naive_local();
    example(pattern, source_name, format, now, Some(now.date()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2024, 5, 1).unwrap().and_hms_opt(9, 5, 7).unwrap()
    }
    fn parts<'a>(input: &'a Path, n: usize) -> NameParts<'a> {
        NameParts { input, n, format: "webp", width: Some(800), height: Some(600) }
    }
    fn ex(pattern: &str) -> String {
        expand_with(pattern, &parts(Path::new("C:/pics/photo.jpg"), 7), now(), NaiveDate::from_ymd_opt(2020, 2, 3))
    }

    #[test]
    fn tokens() {
        assert_eq!(ex("{name}"), "photo");
        assert_eq!(ex("{date}_{name}"), "2024-05-01_photo");
        assert_eq!(ex("{name}-{n}"), "photo-7");
        assert_eq!(ex("{name}_{n:3}"), "photo_007");
        assert_eq!(ex("{name}_{width}x{height}"), "photo_800x600");
        assert_eq!(ex("{created}-{time}"), "2020-02-03-09-05-07");
        assert_eq!(ex("{name}.{ext}.{format}"), "photo.jpg.webp");
    }

    #[test]
    fn unknown_and_broken_tokens_stay_literal() {
        assert_eq!(ex("{nope}_{name}"), "{nope}_photo");
        assert_eq!(ex("a{name"), "a{name");
        assert_eq!(ex("{n:x}"), "7");
    }

    #[test]
    fn unknown_dimensions_are_empty() {
        let p = NameParts { input: Path::new("a.mp3"), n: 1, format: "wav", width: None, height: None };
        assert_eq!(expand_with("{name}_{width}x{height}", &p, now(), None), "a_x");
        assert_eq!(expand_with("{created}", &p, now(), None), "");
    }

    #[test]
    fn sanitizing() {
        assert_eq!(sanitize("a/b\\c:d*e?f\"g<h>i|j"), "a_b_c_d_e_f_g_h_i_j");
        assert_eq!(sanitize("name. . "), "name");
        assert_eq!(sanitize("CON"), "CON_");
        assert_eq!(sanitize("lpt1"), "lpt1_");
        assert_eq!(sanitize("console"), "console");
        assert_eq!(ex("{name}/../x"), "photo_.._x");
    }

    #[test]
    fn double_extension_stem() {
        let p = parts(Path::new("backup.tar.gz"), 1);
        assert_eq!(expand_with("{name}", &p, now(), None), "backup");
    }

    #[test]
    fn named_output_paths() {
        let input = Path::new("C:/pics/photo.jpg");
        let p = parts(input, 2);
        let out = named_output(input, "webp", Some(Path::new("D:/o")), "{name}-{n}", &p);
        assert_eq!(out, PathBuf::from("D:/o/photo-2.webp"));
        assert_eq!(named_output(input, "webp", None, "", &p), PathBuf::from("C:/pics/photo.webp"));
        assert_eq!(named_output(input, "webp", None, "  ", &p), PathBuf::from("C:/pics/photo.webp"));
        assert_eq!(named_output(input, "webp", None, "...", &p), PathBuf::from("C:/pics/photo.webp"));
    }

    #[test]
    fn example_text() {
        assert_eq!(example("{date}_{name}", "photo.jpg", "webp", now(), None), "2024-05-01_photo.webp");
        assert_eq!(example("", "photo.jpg", "webp", now(), None), "photo.webp");
        assert!(uses_dimensions("{name}_{width}") && !uses_dimensions("{name}"));
    }
}
