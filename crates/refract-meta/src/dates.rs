//! Date helpers: local "YYYY-MM-DD HH:MM:SS" strings, EXIF, ffmpeg and PDF date formats.

use chrono::{DateTime, Local, LocalResult, NaiveDate, NaiveDateTime, TimeZone, Utc};
use refract_core::{Error, Result};
use std::time::SystemTime;

pub const DISPLAY: &str = "%Y-%m-%d %H:%M:%S";

/// Parse "2024-05-01", "2024-05-01 12:00", "2024-05-01 12:00:00" (also with `T`) as a local date-time.
pub fn parse(s: &str) -> Result<NaiveDateTime> {
    let s = s.trim();
    for f in ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M"] {
        if let Ok(d) = NaiveDateTime::parse_from_str(s, f) {
            return Ok(d);
        }
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Ok(d.and_hms_opt(0, 0, 0).unwrap());
    }
    Err(Error::other(format!("'{s}' is not a date (use YYYY-MM-DD or YYYY-MM-DD HH:MM:SS)")))
}

pub fn fmt(d: NaiveDateTime) -> String {
    d.format(DISPLAY).to_string()
}

fn local(d: NaiveDateTime) -> Result<DateTime<Local>> {
    match Local.from_local_datetime(&d) {
        LocalResult::Single(t) | LocalResult::Ambiguous(t, _) => Ok(t),
        // A time skipped by daylight saving: nudge forward an hour.
        LocalResult::None => Local
            .from_local_datetime(&(d + chrono::Duration::hours(1)))
            .earliest()
            .ok_or_else(|| Error::other(format!("{} does not exist in the local time zone", fmt(d)))),
    }
}

pub fn to_system(d: NaiveDateTime) -> Result<SystemTime> {
    Ok(local(d)?.into())
}

pub fn from_system(t: SystemTime) -> NaiveDateTime {
    DateTime::<Local>::from(t).naive_local()
}

/// EXIF `YYYY:MM:DD HH:MM:SS` -> local display string.
pub fn from_exif(s: &str) -> Option<String> {
    let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    NaiveDateTime::parse_from_str(s, "%Y:%m:%d %H:%M:%S").ok().map(fmt)
}

pub fn to_exif(s: &str) -> Result<String> {
    Ok(parse(s)?.format("%Y:%m:%d %H:%M:%S").to_string())
}

/// ffmpeg / ISO 8601 (usually UTC) -> local display string.
pub fn from_iso(s: &str) -> Option<String> {
    let s = s.trim();
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some(fmt(d.with_timezone(&Local).naive_local()));
    }
    NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
        .or_else(|_| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S%.f"))
        .ok()
        .map(fmt)
}

/// Local display string -> UTC ISO 8601 as ffmpeg writes it.
pub fn to_iso_utc(s: &str) -> Result<String> {
    let t = local(parse(s)?)?.with_timezone(&Utc);
    Ok(t.format("%Y-%m-%dT%H:%M:%S.000000Z").to_string())
}

/// PDF `D:YYYYMMDDHHmmSSOHH'mm'` -> local display string.
pub fn from_pdf(s: &str) -> Option<String> {
    let s = s.trim().strip_prefix("D:").unwrap_or(s.trim());
    let digits: String = s.chars().take_while(char::is_ascii_digit).collect();
    if digits.len() < 4 {
        return None;
    }
    let n = |a: usize, b: usize, d: u32| digits.get(a..b).and_then(|x| x.parse::<u32>().ok()).unwrap_or(d);
    let naive = NaiveDate::from_ymd_opt(n(0, 4, 1970) as i32, n(4, 6, 1), n(6, 8, 1))?.and_hms_opt(
        n(8, 10, 0),
        n(10, 12, 0),
        n(12, 14, 0),
    )?;
    let rest = &s[digits.len()..];
    let mut chars = rest.chars();
    let offset_secs = match chars.next() {
        Some(sign @ ('+' | '-')) => {
            let tz: String = chars.filter(char::is_ascii_digit).collect();
            let h: i32 = tz.get(0..2).and_then(|x| x.parse().ok()).unwrap_or(0);
            let m: i32 = tz.get(2..4).and_then(|x| x.parse().ok()).unwrap_or(0);
            let v = h * 3600 + m * 60;
            Some(if sign == '-' { -v } else { v })
        }
        Some('Z') => Some(0),
        _ => None,
    };
    match offset_secs.and_then(chrono::FixedOffset::east_opt) {
        Some(off) => {
            let t = off.from_local_datetime(&naive).single()?;
            Some(fmt(t.with_timezone(&Local).naive_local()))
        }
        None => Some(fmt(naive)),
    }
}

pub fn to_pdf(s: &str) -> Result<String> {
    let t = local(parse(s)?)?;
    let secs = t.offset().local_minus_utc();
    let (sign, a) = if secs < 0 { ('-', -secs) } else { ('+', secs) };
    Ok(format!("D:{}{sign}{:02}'{:02}'", t.format("%Y%m%d%H%M%S"), a / 3600, a % 3600 / 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats() {
        assert_eq!(fmt(parse("2024-05-01").unwrap()), "2024-05-01 00:00:00");
        assert_eq!(fmt(parse("2024-05-01 12:30").unwrap()), "2024-05-01 12:30:00");
        assert_eq!(fmt(parse("2024-05-01T12:30:45").unwrap()), "2024-05-01 12:30:45");
        assert!(parse("yesterday").is_err());
    }

    #[test]
    fn exif_pdf_iso_roundtrip() {
        assert_eq!(from_exif(&to_exif("2021-02-03 04:05:06").unwrap()).unwrap(), "2021-02-03 04:05:06");
        assert_eq!(from_pdf(&to_pdf("2021-02-03 04:05:06").unwrap()).unwrap(), "2021-02-03 04:05:06");
        assert_eq!(from_iso(&to_iso_utc("2021-02-03 04:05:06").unwrap()).unwrap(), "2021-02-03 04:05:06");
        assert!(from_pdf("D:20240101120000Z").is_some());
    }
}
