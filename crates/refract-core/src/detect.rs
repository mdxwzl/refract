//! Format detection: magic bytes → container inspection → text sniffing → extension.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::format::{self, Format};
use crate::{Error, Result};

const SNIFF_LEN: usize = 8192;

/// Detect the format of a file. Content wins over extension, except where the
/// content is ambiguous (e.g. text formats, generic zip/xml containers) and the
/// extension refines it.
pub fn detect(path: &Path) -> Result<&'static Format> {
    let mut file = File::open(path)?;
    let mut buf = vec![0u8; SNIFF_LEN];
    let n = read_up_to(&mut file, &mut buf)?;
    buf.truncate(n);
    let by_ext = format::from_path(path);

    if let Some(f) = detect_bytes(&buf, by_ext) {
        // Zip containers: look inside to find the real type.
        if f.id == "zip" {
            if let Some(inner) = inspect_zip(&mut file) {
                return Ok(inner);
            }
            // Extension may say jar/apk/cbz/epub/etc. – trust it if it is zip-based.
            if let Some(e) = by_ext.filter(|e| ZIP_BASED.contains(&e.id)) {
                return Ok(e);
            }
        }
        return Ok(f);
    }
    by_ext.ok_or_else(|| Error::UndetectedFormat(path.to_path_buf()))
}

/// Detect from an in-memory prefix (stdin). `hint` is an extension-derived guess.
pub fn detect_bytes(buf: &[u8], hint: Option<&'static Format>) -> Option<&'static Format> {
    if buf.is_empty() {
        return hint;
    }
    if let Some(f) = magic(buf, hint) {
        return Some(f);
    }
    if let Some(f) = infer::get(buf).and_then(|t| map_infer(t.extension(), hint)) {
        return Some(f);
    }
    sniff_text(buf, hint)
}

/// Formats stored as zip files that we can only tell apart by extension.
const ZIP_BASED: &[&str] = &[
    "zip", "jar", "apk", "cbz", "epub", "docx", "xlsx", "pptx", "ppsx", "odt", "ods", "odp", "odg", "vsdx", "3mf",
    "pages", "numbers", "key", "xps", "htmlz", "txtz", "ipynb", "xlsb",
];

/// Hand-written signatures that `infer` lacks or gets wrong.
fn magic(b: &[u8], hint: Option<&'static Format>) -> Option<&'static Format> {
    let g = |id: &str| format::get(id);
    let starts = |sig: &[u8]| b.starts_with(sig);

    if starts(b"qoif") {
        return g("qoi");
    }
    if starts(b"farbfeld") {
        return g("ff");
    }
    if starts(b"8BPS") {
        return g("psd");
    }
    if starts(b"gimp xcf") {
        return g("xcf");
    }
    if starts(b"DDS ") {
        return g("dds");
    }
    if starts(b"icns") {
        return g("icns");
    }
    if starts(b"#?RADIANCE") || starts(b"#?RGBE") {
        return g("hdr");
    }
    if starts(&[0x76, 0x2f, 0x31, 0x01]) {
        return g("exr");
    }
    if starts(b"\xFF\x0A") || starts(b"\x00\x00\x00\x0CJXL \r\n\x87\n") {
        return g("jxl");
    }
    if b.len() >= 4
        && b[0] == 0
        && b[1] == 0
        && (b[2] == 1 || b[2] == 2)
        && b[3] == 0
        && hint.is_some_and(|h| h.id == "ico" || h.id == "cur")
    {
        return hint;
    }
    if b.len() > 2 && b[0] == 0x0A && b[1] <= 5 && b[2] == 1 {
        return g("pcx");
    }
    if starts(b"P1") || starts(b"P4") {
        return g("pbm");
    }
    if starts(b"P2") || starts(b"P5") {
        return g("pgm");
    }
    if starts(b"P3") || starts(b"P6") {
        return g("ppm");
    }
    if starts(b"P7") {
        return g("pam");
    }
    if starts(b"%!PS-Adobe") {
        return if b.windows(4).take(64).any(|w| w == b"EPSF") { g("eps") } else { g("ps") };
    }
    if starts(&[0xC5, 0xD0, 0xD3, 0xC6]) {
        return g("eps");
    }
    if starts(&[0xD7, 0xCD, 0xC6, 0x9A]) {
        return g("wmf");
    }
    if b.len() > 44 && starts(&[1, 0, 0, 0]) && &b[40..44] == b" EMF" {
        return g("emf");
    }
    if starts(b"AT&TFORM") {
        return g("djvu");
    }
    if starts(b"glTF") {
        return g("glb");
    }
    if starts(b"Kaydara FBX Binary") {
        return g("fbx");
    }
    if starts(b"ply\n") || starts(b"ply\r\n") {
        return g("ply");
    }
    if starts(b"solid ") && hint.is_some_and(|h| h.id == "stl") {
        return hint;
    }
    if starts(b"OFF\n") || starts(b"OFF\r\n") {
        return g("off");
    }
    if starts(b"wOFF") {
        return g("woff");
    }
    if starts(b"wOF2") {
        return g("woff2");
    }
    if starts(b"ttcf") {
        return g("ttc");
    }
    if starts(b"OTTO") {
        return g("otf");
    }
    if starts(&[0, 1, 0, 0]) && hint.is_some_and(|h| h.category == crate::Category::Font) {
        return g("ttf");
    }
    if starts(b"SQLite format 3\0") {
        return g("sqlite");
    }
    if starts(b"PAR1") {
        return g("parquet");
    }
    if starts(b"ARROW1") {
        return g("arrow");
    }
    if starts(b"BOOKMOBI") || (b.len() > 68 && &b[60..68] == b"BOOKMOBI") {
        return g("mobi");
    }
    if starts(b"ITOLITLS") {
        return g("lit");
    }
    if starts(b"YUV4MPEG2") {
        return g("y4m");
    }
    if starts(b"MThd") {
        return g("mid");
    }
    if starts(b"wvpk") {
        return g("wv");
    }
    if starts(b"MAC ") {
        return g("ape");
    }
    if starts(b"#!AMR") {
        return g("amr");
    }
    if starts(b"caff") {
        return g("caf");
    }
    if starts(b".snd") {
        return g("au");
    }
    if starts(b"Creative Voice File") {
        return g("voc");
    }
    if starts(b"{\\rtf") {
        return g("rtf");
    }
    if starts(b"bplist00") {
        return g("plist");
    }
    // ISO 9660: "CD001" at 0x8001 – beyond SNIFF_LEN; rely on extension.
    // RIFF sub-types
    if starts(b"RIFF") && b.len() >= 12 {
        match &b[8..12] {
            b"WAVE" => return g("wav"),
            b"AVI " => return g("avi"),
            b"WEBP" => return g("webp"),
            _ => {}
        }
    }
    // ISO-BMFF (mp4/mov/heic/avif/3gp/m4a) – check the brand.
    if b.len() >= 12 && &b[4..8] == b"ftyp" {
        let brand = &b[8..12];
        let compat = &b[8..b.len().min(64)];
        let has = |x: &[u8]| compat.windows(4).any(|w| w == x);
        return match brand {
            b"avif" | b"avis" => g("avif"),
            b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" | b"mif1" | b"msf1" => {
                if has(b"avif") {
                    g("avif")
                } else {
                    g("heic")
                }
            }
            b"crx " => g("cr3"),
            b"qt  " => g("mov"),
            b"M4A " | b"M4B " | b"M4P " => hint.filter(|h| h.id == "m4r").or_else(|| g("m4a")),
            b"M4V " | b"M4VH" | b"M4VP" => g("m4v"),
            b"3gp4" | b"3gp5" | b"3gp6" | b"3ge6" | b"3gg6" => g("3gp"),
            b"3g2a" | b"3g2b" | b"3g2c" => g("3g2"),
            b"f4v " => g("f4v"),
            b"jp2 " => g("jp2"),
            b"jxl " => g("jxl"),
            _ => hint
                .filter(|h| matches!(h.category, crate::Category::Video | crate::Category::Audio))
                .or_else(|| g("mp4")),
        };
    }
    // Matroska/WebM: EBML header + DocType
    if starts(&[0x1A, 0x45, 0xDF, 0xA3]) {
        let head = &b[..b.len().min(64)];
        if head.windows(4).any(|w| w == b"webm") {
            return g("webm");
        }
        return hint.filter(|h| h.id == "mka").or_else(|| g("mkv"));
    }
    // Ogg: distinguish codecs
    if starts(b"OggS") {
        let head = &b[..b.len().min(128)];
        let has = |x: &[u8]| head.windows(x.len()).any(|w| w == x);
        if has(b"OpusHead") {
            return g("opus");
        }
        if has(b"\x80theora") {
            return g("ogv");
        }
        if has(b"Speex") {
            return g("spx");
        }
        return g("ogg");
    }
    // FORM/AIFF
    if starts(b"FORM") && b.len() >= 12 && (&b[8..12] == b"AIFF" || &b[8..12] == b"AIFC") {
        return g("aiff");
    }
    // Raw camera formats are TIFF-based: trust the extension.
    if (starts(b"II*\0") || starts(b"MM\0*") || starts(b"IIRO") || starts(b"IIU\0") || starts(b"FUJIFILMCCD-RAW"))
        && hint.is_some_and(|h| RAW.contains(&h.id))
    {
        return hint;
    }
    // MPEG-TS: sync byte every 188 bytes
    if b.len() >= 188 * 3 && b[0] == 0x47 && b[188] == 0x47 && b[376] == 0x47 {
        return g("ts");
    }
    // Compound File Binary (doc/xls/ppt/msg/vsd…): rely on extension.
    if starts(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        return hint.filter(|h| ["doc", "xls", "ppt", "vsdx", "wpd"].contains(&h.id)).or_else(|| g("doc"));
    }
    None
}

pub(crate) const RAW: &[&str] = &["dng", "cr2", "cr3", "crw", "nef", "arw", "orf", "rw2", "raf", "pef", "srw"];

fn map_infer(ext: &str, hint: Option<&'static Format>) -> Option<&'static Format> {
    let id = match ext {
        "jpg" | "jpeg" => "jpg",
        "tif" => {
            if let Some(h) = hint.filter(|h| RAW.contains(&h.id)) {
                return Some(h);
            }
            "tiff"
        }
        "gz" | "bz2" | "xz" | "zst" => {
            // tar.gz etc. can only be told apart by extension.
            if let Some(h) = hint.filter(|h| h.id.starts_with("tar.") || h.id == "svgz") {
                return Some(h);
            }
            ext
        }
        "mpg" => "mpeg",
        "msi" => return hint,
        // Text containers: let sniff_text look closer (svg/fb2/plist… are xml too).
        "xml" | "html" => return None,
        other => other,
    };
    format::get(id)
}

/// Inspect the entries of a zip file to identify OOXML/ODF/EPUB/etc.
fn inspect_zip(file: &mut File) -> Option<&'static Format> {
    file.seek(SeekFrom::Start(0)).ok()?;
    let mut zip = zip::ZipArchive::new(file).ok()?;
    let g = |id: &str| format::get(id);

    // ODF & EPUB: uncompressed "mimetype" entry.
    if let Ok(mut m) = zip.by_name("mimetype") {
        let mut s = String::new();
        let _ = m.read_to_string(&mut s);
        let s = s.trim();
        return match s {
            "application/epub+zip" => g("epub"),
            "application/vnd.oasis.opendocument.text" | "application/vnd.oasis.opendocument.text-template" => g("odt"),
            "application/vnd.oasis.opendocument.spreadsheet"
            | "application/vnd.oasis.opendocument.spreadsheet-template" => g("ods"),
            "application/vnd.oasis.opendocument.presentation"
            | "application/vnd.oasis.opendocument.presentation-template" => g("odp"),
            "application/vnd.oasis.opendocument.graphics" => g("odg"),
            _ => None,
        };
    }
    let names: Vec<String> = zip.file_names().map(std::string::ToString::to_string).collect();
    let has = |p: &str| names.iter().any(|n| n.starts_with(p));
    if has("word/") {
        return g("docx");
    }
    if has("xl/") {
        return if names.iter().any(|n| n.ends_with(".bin") && n.starts_with("xl/workbook")) {
            g("xlsb")
        } else {
            g("xlsx")
        };
    }
    if has("ppt/") {
        return g("pptx");
    }
    if has("visio/") {
        return g("vsdx");
    }
    if has("3D/") && has("[Content_Types].xml") {
        return g("3mf");
    }
    if has("FixedDocSeq.fdseq") || has("Documents/1/FixedDocument.fdoc") {
        return g("xps");
    }
    if has("Index/Document.iwa") || has("index.xml") && has("QuickLook/") {
        // iWork: cannot reliably tell pages/numbers/key apart without the extension.
        return None;
    }
    if has("AndroidManifest.xml") && has("classes.dex") {
        return g("apk");
    }
    if has("META-INF/MANIFEST.MF") {
        return g("jar");
    }
    let image_exts = [".jpg", ".jpeg", ".png", ".webp", ".gif", ".avif"];
    if !names.is_empty()
        && names.iter().filter(|n| !n.ends_with('/')).all(|n| {
            image_exts.iter().any(|e| n.to_ascii_lowercase().ends_with(e)) || n.ends_with(".xml") || n.ends_with(".txt")
        })
    {
        // Pure image archive: a comic. Only claim it if the extension agrees.
        return None;
    }
    None
}

/// Identify text formats by content (JSON, XML, SVG, HTML …). Only used when
/// no binary signature matched.
fn sniff_text(buf: &[u8], hint: Option<&'static Format>) -> Option<&'static Format> {
    let text = match std::str::from_utf8(buf) {
        Ok(t) => t,
        // a cut-off multibyte char at the end of the sniff window is fine
        Err(e) if e.valid_up_to() > buf.len().saturating_sub(4) => std::str::from_utf8(&buf[..e.valid_up_to()]).ok()?,
        Err(_) => return hint,
    };
    let t = text.trim_start_matches('\u{feff}').trim_start();
    let lower: String = t.chars().take(512).collect::<String>().to_ascii_lowercase();

    // If the extension names a text-based format, trust it – content sniffing
    // cannot tell Markdown from plain text or TOML from INI reliably.
    if let Some(h) = hint.filter(|h| is_text_format(h)) {
        return Some(h);
    }

    if lower.starts_with("<?xml") || lower.starts_with('<') {
        if lower.contains("<svg") {
            return format::get("svg");
        }
        if lower.starts_with("<!doctype html") || lower.contains("<html") {
            return format::get("html");
        }
        if lower.contains("<fictionbook") {
            return format::get("fb2");
        }
        if lower.contains("<collada") {
            return format::get("dae");
        }
        if lower.contains("<tt ") || lower.contains("<tt>") {
            return format::get("ttml");
        }
        if lower.contains("<!doctype plist") || lower.contains("<plist") {
            return format::get("plist");
        }
        if lower.contains("<sami>") {
            return format::get("smi");
        }
        return format::get("xml");
    }
    if lower.starts_with("webvtt") {
        return format::get("vtt");
    }
    if lower.starts_with("[script info]") {
        return format::get("ass");
    }
    if (t.starts_with('{') || t.starts_with('[')) && serde_json::from_str::<serde_json::Value>(t).is_ok() {
        if t.contains("\"nbformat\"") {
            return format::get("ipynb");
        }
        if t.contains("\"asset\"") && t.contains("\"version\"") && t.contains("\"meshes\"") {
            return format::get("gltf");
        }
        return format::get("json");
    }
    if t.starts_with('{')
        && t.lines().take(5).all(|l| l.trim().is_empty() || serde_json::from_str::<serde_json::Value>(l).is_ok())
    {
        return format::get("jsonl");
    }
    if looks_like_srt(t) {
        return format::get("srt");
    }
    if t.starts_with("\\documentclass") || t.starts_with("\\begin{document}") {
        return format::get("tex");
    }
    if t.starts_with("---\n") || t.starts_with("---\r\n") || t.starts_with("%YAML") {
        return format::get("yaml");
    }
    if lower.starts_with("solid ") {
        return format::get("stl");
    }
    if t.starts_with("# ") || t.starts_with("## ") {
        return format::get("md");
    }
    hint.or_else(|| format::get("txt"))
}

fn is_text_format(f: &Format) -> bool {
    use crate::Category::*;
    matches!(f.category, Data | Subtitle | Document) && f.mime.starts_with("text/")
        || [
            "json", "jsonl", "json5", "yaml", "toml", "xml", "ini", "ron", "csv", "tsv", "svg", "obj", "off", "gltf",
            "dae", "tex", "ipynb", "fb2", "ttml", "smi", "dxf", "fodt", "fods", "docbook",
        ]
        .contains(&f.id)
}

fn looks_like_srt(t: &str) -> bool {
    let mut lines = t.lines();
    let first = lines.next().unwrap_or("").trim();
    let second = lines.next().unwrap_or("");
    first.chars().all(|c| c.is_ascii_digit()) && !first.is_empty() && second.contains("-->")
}

fn read_up_to(r: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        match r.read(&mut buf[total..])? {
            0 => break,
            n => total += n,
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(bytes: &[u8], ext: Option<&str>) -> Option<&'static str> {
        detect_bytes(bytes, ext.and_then(format::get)).map(|f| f.id)
    }

    #[test]
    fn signatures() {
        assert_eq!(d(b"\x89PNG\r\n\x1a\n0000", None), Some("png"));
        assert_eq!(d(b"qoif....", None), Some("qoi"));
        assert_eq!(d(b"RIFF\0\0\0\0WAVEfmt ", None), Some("wav"));
        assert_eq!(d(b"\0\0\0\x1cftypheic\0\0\0\0mif1heic", None), Some("heic"));
        assert_eq!(d(b"\0\0\0\x1cftypavif\0\0\0\0", None), Some("avif"));
        assert_eq!(d(b"\0\0\0\x1cftypisom\0\0\0\0", None), Some("mp4"));
        assert_eq!(d(b"%PDF-1.7\n", None), Some("pdf"));
    }

    #[test]
    fn text() {
        assert_eq!(d(b"{\"a\": 1}", None), Some("json"));
        assert_eq!(d(b"<?xml version=\"1.0\"?><svg xmlns=\"\">", None), Some("svg"));
        assert_eq!(d(b"<!DOCTYPE html><html>", None), Some("html"));
        assert_eq!(d(b"1\n00:00:01,000 --> 00:00:02,000\nhi\n", None), Some("srt"));
        assert_eq!(d(b"WEBVTT\n\n", None), Some("vtt"));
        assert_eq!(d(b"a,b\n1,2\n", Some("csv")), Some("csv"));
        assert_eq!(d(b"key = 1\n", Some("toml")), Some("toml"));
        assert_eq!(d(b"hello world", None), Some("txt"));
    }
}
