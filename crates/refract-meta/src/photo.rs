//! Photos: EXIF read (kamadak-exif) and write (`little_exif`); JPEG/PNG segment stripping.

use crate::{Field, FieldKind, Group, StripOptions, StripReport, dates};
use exif::{In, Reader, Tag, Value};
use little_exif::exif_tag::ExifTag;
use little_exif::filetype::FileExtension;
use little_exif::ifd::ExifTagGroup;
use little_exif::metadata::Metadata;
use little_exif::rational::uR64;
use refract_core::{Error, Result};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

pub const KEYS: &[&str] = &[
    "date-taken",
    "date-digitized",
    "make",
    "model",
    "lens",
    "orientation",
    "gps",
    "artist",
    "copyright",
    "description",
];

fn ascii(e: &exif::Exif, tag: Tag) -> Option<String> {
    let f = e.get_field(tag, In::PRIMARY)?;
    let s = match &f.value {
        Value::Ascii(v) => {
            v.iter().map(|b| String::from_utf8_lossy(b).trim().to_string()).collect::<Vec<_>>().join(" ")
        }
        _ => f.display_value().to_string(),
    };
    let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string();
    (!s.is_empty()).then_some(s)
}

fn gps_coord(e: &exif::Exif, val: Tag, reference: Tag) -> Option<f64> {
    let f = e.get_field(val, In::PRIMARY)?;
    let Value::Rational(v) = &f.value else { return None };
    if v.len() < 3 {
        return None;
    }
    let mut d = v[0].to_f64() + v[1].to_f64() / 60.0 + v[2].to_f64() / 3600.0;
    if matches!(ascii(e, reference).as_deref(), Some("S" | "W")) {
        d = -d;
    }
    Some(d)
}

fn read_exif(path: &Path) -> Option<exif::Exif> {
    let f = File::open(path).ok()?;
    Reader::new().read_from_container(&mut BufReader::new(f)).ok()
}

fn gps_string(e: &exif::Exif) -> Option<String> {
    let lat = gps_coord(e, Tag::GPSLatitude, Tag::GPSLatitudeRef)?;
    let lon = gps_coord(e, Tag::GPSLongitude, Tag::GPSLongitudeRef)?;
    Some(format!("{lat:.6},{lon:.6}"))
}

pub fn read(path: &Path) -> Group {
    let e = read_exif(path);
    let t = |tag: Tag| e.as_ref().and_then(|e| ascii(e, tag));
    let dt = |tag: Tag| t(tag).and_then(|s| dates::from_exif(&s).or(Some(s)));
    let orientation = e
        .as_ref()
        .and_then(|e| e.get_field(Tag::Orientation, In::PRIMARY))
        .and_then(|f| f.value.get_uint(0))
        .map(|v| v.to_string());
    use FieldKind::*;
    let fields = vec![
        Field::new("date-taken", "Date taken", Datetime, dt(Tag::DateTimeOriginal), true),
        Field::new("date-digitized", "Date digitized", Datetime, dt(Tag::DateTimeDigitized), true),
        Field::new("make", "Camera make", Text, t(Tag::Make), true),
        Field::new("model", "Camera model", Text, t(Tag::Model), true),
        Field::new("lens", "Lens", Text, t(Tag::LensModel), true),
        Field::new("orientation", "Orientation", Number, orientation, true),
        Field::new("gps", "GPS (lat,lon)", Text, e.as_ref().and_then(gps_string), true),
        Field::new("artist", "Artist", Text, t(Tag::Artist), true),
        Field::new("copyright", "Copyright", Text, t(Tag::Copyright), true),
        Field::new("description", "Description", Text, t(Tag::ImageDescription), true),
    ];
    Group { id: "photo".into(), label: "Photo".into(), fields }
}

fn is_png(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"))
}

fn open_meta(path: &Path) -> Metadata {
    Metadata::new_from_path(path).unwrap_or_else(|_| Metadata::new())
}

/// PNG with its EXIF replaced by one standard `eXIf` chunk (`little_exif` writes a zTXt "raw profile", which most
/// readers, including Windows, ignore).
fn png_with_exif(data: &[u8], tiff: Option<&[u8]>) -> Result<Vec<u8>> {
    let bad = || Error::other("damaged PNG file");
    if data.len() < 8 {
        return Err(bad());
    }
    let mut out = data[..8].to_vec();
    let mut i = 8;
    let mut inserted = false;
    while i + 12 <= data.len() {
        let len = u32::from_be_bytes(data[i..i + 4].try_into().unwrap()) as usize;
        let end = i + 12 + len;
        if end > data.len() {
            return Err(bad());
        }
        let ty = &data[i + 4..i + 8];
        let body = &data[i + 8..i + 8 + len];
        let old_exif =
            ty == b"eXIf" || (matches!(ty, b"zTXt" | b"tEXt" | b"iTXt") && body.starts_with(b"Raw profile type exif"));
        if !old_exif {
            out.extend_from_slice(&data[i..end]);
        }
        if ty == b"IHDR"
            && !inserted
            && let Some(t) = tiff
        {
            out.extend_from_slice(&(t.len() as u32).to_be_bytes());
            out.extend_from_slice(b"eXIf");
            out.extend_from_slice(t);
            let mut h = crc32fast::Hasher::new();
            h.update(b"eXIf");
            h.update(t);
            out.extend_from_slice(&h.finalize().to_be_bytes());
            inserted = true;
        }
        i = end;
    }
    out.extend_from_slice(&data[i.min(data.len())..]);
    Ok(out)
}

fn save_meta(m: &Metadata, path: &Path) -> Result<()> {
    if is_png(path) {
        let has_tags = m.get_ifds().iter().any(|i| !i.get_tags().is_empty());
        let tiff = if has_tags {
            let seg = m.as_u8_vec(FileExtension::JPEG)?;
            if seg.len() < 10 || &seg[4..10] != b"Exif\0\0" {
                return Err(Error::other("could not encode the EXIF data"));
            }
            Some(seg[10..].to_vec())
        } else {
            None
        };
        let data = png_with_exif(&std::fs::read(path)?, tiff.as_deref())?;
        return write_atomic(path, &data);
    }
    m.write_to_file(path).map_err(|e| Error::other(format!("could not write EXIF: {e}")))
}

fn remove_gps(m: &mut Metadata) {
    for hex in 0u16..=0x20 {
        m.remove_tag_by_hex_group(hex, ExifTagGroup::GPS);
    }
}

fn dms(v: f64) -> Vec<uR64> {
    let v = v.abs();
    let d = v.floor();
    let m = ((v - d) * 60.0).floor();
    let s = ((v - d) * 60.0 - m) * 60.0;
    vec![
        uR64 { nominator: d as u32, denominator: 1 },
        uR64 { nominator: m as u32, denominator: 1 },
        uR64 { nominator: (s * 10_000.0).round() as u32, denominator: 10_000 },
    ]
}

fn parse_gps(s: &str) -> Result<(f64, f64)> {
    let bad = || Error::other(format!("'{s}' is not a location (use latitude,longitude, e.g. 48.137,11.575)"));
    let (a, b) = s.split_once(',').ok_or_else(bad)?;
    let (lat, lon) = (a.trim().parse::<f64>().map_err(|_| bad())?, b.trim().parse::<f64>().map_err(|_| bad())?);
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return Err(bad());
    }
    Ok((lat, lon))
}

pub fn write(path: &Path, changes: &BTreeMap<String, Option<String>>) -> Result<()> {
    let mut m = open_meta(path);
    for (key, value) in changes {
        let v = value.as_deref().map(str::trim).filter(|v| !v.is_empty());
        macro_rules! text {
            ($variant:ident) => {{
                match v {
                    Some(v) => m.set_tag(ExifTag::$variant(v.to_string())),
                    None => {
                        m.remove_tag(ExifTag::$variant(String::new()));
                    }
                }
            }};
        }
        match key.as_str() {
            "date-taken" => match v {
                Some(v) => m.set_tag(ExifTag::DateTimeOriginal(dates::to_exif(v)?)),
                None => {
                    m.remove_tag(ExifTag::DateTimeOriginal(String::new()));
                }
            },
            "date-digitized" => match v {
                Some(v) => m.set_tag(ExifTag::CreateDate(dates::to_exif(v)?)),
                None => {
                    m.remove_tag(ExifTag::CreateDate(String::new()));
                }
            },
            "make" => text!(Make),
            "model" => text!(Model),
            "lens" => text!(LensModel),
            "artist" => text!(Artist),
            "copyright" => text!(Copyright),
            "description" => text!(ImageDescription),
            "orientation" => match v {
                Some(v) => {
                    let n: u16 =
                        v.parse().ok().filter(|n| (1..=8).contains(n)).ok_or_else(|| {
                            Error::other(format!("orientation must be a number from 1 to 8, got '{v}'"))
                        })?;
                    m.set_tag(ExifTag::Orientation(vec![n]));
                }
                None => {
                    m.remove_tag(ExifTag::Orientation(vec![1]));
                }
            },
            "gps" => {
                remove_gps(&mut m);
                if let Some(v) = v {
                    let (lat, lon) = parse_gps(v)?;
                    m.set_tag(ExifTag::GPSVersionID(vec![2, 3, 0, 0]));
                    m.set_tag(ExifTag::GPSLatitudeRef((if lat < 0.0 { "S" } else { "N" }).into()));
                    m.set_tag(ExifTag::GPSLatitude(dms(lat)));
                    m.set_tag(ExifTag::GPSLongitudeRef((if lon < 0.0 { "W" } else { "E" }).into()));
                    m.set_tag(ExifTag::GPSLongitude(dms(lon)));
                }
            }
            _ => {}
        }
    }
    save_meta(&m, path)
}

// ---------------------------------------------------------------- strip

enum Container {
    Jpeg,
    Png,
    Other,
}

fn container(data: &[u8]) -> Container {
    if data.starts_with(&[0xFF, 0xD8]) {
        Container::Jpeg
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Container::Png
    } else {
        Container::Other
    }
}

/// JPEG without EXIF/XMP/IPTC/comment segments. Colour profiles (APP2 ICC) and everything else stay.
fn strip_jpeg(data: &[u8], report: &mut StripReport) -> Result<Vec<u8>> {
    let bad = || Error::other("damaged JPEG file");
    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(&data[..2]);
    let mut i = 2;
    loop {
        if i + 1 >= data.len() {
            out.extend_from_slice(&data[i.min(data.len())..]);
            break;
        }
        if data[i] != 0xFF {
            return Err(bad());
        }
        let marker = data[i + 1];
        if marker == 0xFF {
            // fill byte
            out.push(0xFF);
            i += 1;
            continue;
        }
        // markers without a length
        if marker == 0x01 || (0xD0..=0xD9).contains(&marker) {
            out.extend_from_slice(&data[i..i + 2]);
            i += 2;
            if marker == 0xD9 {
                out.extend_from_slice(&data[i..]);
                break;
            }
            continue;
        }
        if i + 4 > data.len() {
            return Err(bad());
        }
        let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        let end = i + 2 + len;
        if len < 2 || end > data.len() {
            return Err(bad());
        }
        let body = &data[i + 4..end];
        let what = match marker {
            0xE1 if body.starts_with(b"Exif\0\0") => Some("EXIF"),
            0xE1 if body.starts_with(b"http://ns.adobe.com/") => Some("XMP"),
            0xED => Some("IPTC"),
            0xEC => Some("Ducky"),
            0xFE => Some("comment"),
            _ => None,
        };
        match what {
            Some(w) => report.push(w),
            None => out.extend_from_slice(&data[i..end]),
        }
        i = end;
        if marker == 0xDA {
            // start of scan: the rest is entropy-coded data
            out.extend_from_slice(&data[i..]);
            break;
        }
    }
    Ok(out)
}

/// PNG without eXIf/XMP/text/time chunks.
fn strip_png(data: &[u8], report: &mut StripReport) -> Result<Vec<u8>> {
    let bad = || Error::other("damaged PNG file");
    let mut out = data[..8].to_vec();
    let mut i = 8;
    while i + 12 <= data.len() {
        let len = u32::from_be_bytes(data[i..i + 4].try_into().unwrap()) as usize;
        let end = i + 12 + len;
        if end > data.len() {
            return Err(bad());
        }
        let ty = &data[i + 4..i + 8];
        let body = &data[i + 8..i + 8 + len];
        let what = match ty {
            b"eXIf" => Some("EXIF"),
            b"tIME" => Some("timestamp"),
            b"iTXt" if body.starts_with(b"XML:com.adobe.xmp") => Some("XMP"),
            b"tEXt" | b"zTXt" | b"iTXt" => {
                if body.starts_with(b"Raw profile type exif") || body.starts_with(b"Raw profile type APP1") {
                    Some("EXIF")
                } else if body.starts_with(b"Raw profile type iptc") {
                    Some("IPTC")
                } else if body.starts_with(b"Raw profile type xmp") {
                    Some("XMP")
                } else {
                    Some("text")
                }
            }
            _ => None,
        };
        match what {
            Some(w) => report.push(w),
            None => out.extend_from_slice(&data[i..end]),
        }
        i = end;
    }
    out.extend_from_slice(&data[i.min(data.len())..]);
    Ok(out)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("refract-tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok(())
}

pub fn strip(path: &Path, opts: &StripOptions) -> Result<StripReport> {
    let mut report = StripReport::default();
    let exif = read_exif(path);
    let has_gps =
        exif.as_ref().is_some_and(|e| gps_string(e).is_some() || e.get_field(Tag::GPSVersionID, In::PRIMARY).is_some());

    if opts.gps_only {
        if has_gps {
            let mut m = open_meta(path);
            remove_gps(&mut m);
            save_meta(&m, path)?;
            report.push("GPS");
        }
        return Ok(report);
    }

    let orientation = exif
        .as_ref()
        .and_then(|e| e.get_field(Tag::Orientation, In::PRIMARY))
        .and_then(|f| f.value.get_uint(0))
        .filter(|o| (2..=8).contains(o));
    if has_gps {
        report.push("GPS");
    }
    let data = std::fs::read(path)?;
    let mut removed = StripReport::default();
    let new = match container(&data) {
        Container::Jpeg => Some(strip_jpeg(&data, &mut removed)?),
        Container::Png => Some(strip_png(&data, &mut removed)?),
        Container::Other => None,
    };
    match new {
        Some(bytes) => {
            if removed.is_empty() {
                return Ok(StripReport::default());
            }
            write_atomic(path, &bytes)?;
        }
        None => {
            if exif.is_none() {
                return Ok(StripReport::default());
            }
            Metadata::file_clear_metadata(path).map_err(|e| Error::other(format!("could not remove EXIF: {e}")))?;
            removed.push("EXIF");
        }
    }
    // order: EXIF, GPS, then the rest
    let mut ordered = StripReport::default();
    for r in removed.removed.iter().filter(|r| *r == "EXIF") {
        ordered.push(r);
    }
    for r in report.removed.iter() {
        ordered.push(r);
    }
    for r in removed.removed.iter() {
        ordered.push(r);
    }
    if opts.keep_orientation
        && let Some(o) = orientation
    {
        let mut m = Metadata::new();
        m.set_tag(ExifTag::Orientation(vec![o as u16]));
        save_meta(&m, path)?;
    }
    Ok(ordered)
}
