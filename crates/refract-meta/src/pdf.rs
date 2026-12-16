//! PDF document info (Info dictionary) and XMP via lopdf.

use crate::{Field, FieldKind, Group, StripOptions, StripReport, dates};
use lopdf::{Dictionary, Document, Object, ObjectId, StringFormat};
use refract_core::{Error, Result};
use std::collections::BTreeMap;
use std::path::Path;

pub const KEYS: &[&str] =
    &["title", "author", "subject", "keywords", "creator", "producer", "creation-date", "mod-date"];

/// (key, label, Info entry, kind)
const FIELDS: &[(&str, &str, &str, FieldKind)] = &[
    ("title", "Title", "Title", FieldKind::Text),
    ("author", "Author", "Author", FieldKind::Text),
    ("subject", "Subject", "Subject", FieldKind::Text),
    ("keywords", "Keywords", "Keywords", FieldKind::Text),
    ("creator", "Creator", "Creator", FieldKind::Text),
    ("producer", "Producer", "Producer", FieldKind::Text),
    ("creation-date", "Created", "CreationDate", FieldKind::Datetime),
    ("mod-date", "Modified", "ModDate", FieldKind::Datetime),
];

fn load(path: &Path) -> Result<Document> {
    let doc = Document::load(path).map_err(|e| Error::other(format!("could not read the PDF: {e}")))?;
    if doc.is_encrypted() {
        return Err(Error::Unsupported("encrypted PDFs cannot be edited".into()));
    }
    Ok(doc)
}

fn decode(b: &[u8]) -> String {
    if b.starts_with(&[0xFE, 0xFF]) {
        let u: Vec<u16> = b[2..].as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        String::from_utf16_lossy(&u)
    } else if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(&b[3..]).into_owned()
    } else {
        // PDFDocEncoding is Latin-1 for the characters people actually use.
        b.iter().map(|&c| c as char).collect()
    }
}

fn encode(s: &str) -> Object {
    if s.is_ascii() {
        Object::String(s.as_bytes().to_vec(), StringFormat::Literal)
    } else {
        let mut v = vec![0xFE, 0xFF];
        for u in s.encode_utf16() {
            v.extend_from_slice(&u.to_be_bytes());
        }
        Object::String(v, StringFormat::Hexadecimal)
    }
}

fn info_id(doc: &Document) -> Option<ObjectId> {
    doc.trailer.get(b"Info").ok().and_then(|o| o.as_reference().ok())
}

fn info_dict(doc: &Document) -> Option<&Dictionary> {
    match doc.trailer.get(b"Info").ok()? {
        Object::Reference(id) => doc.get_dictionary(*id).ok(),
        Object::Dictionary(d) => Some(d),
        _ => None,
    }
}

pub fn read(path: &Path) -> Result<Group> {
    let doc = load(path)?;
    let info = info_dict(&doc);
    let fields = FIELDS
        .iter()
        .map(|(key, label, entry, kind)| {
            let v = info
                .and_then(|d| d.get(entry.as_bytes()).ok())
                .and_then(|o| o.as_str().ok())
                .map(decode)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let v = if *kind == FieldKind::Datetime { v.map(|s| dates::from_pdf(&s).unwrap_or(s)) } else { v };
            Field::new(key, label, *kind, v, true)
        })
        .collect();
    Ok(Group { id: "document".into(), label: "Document".into(), fields })
}

fn save(mut doc: Document, path: &Path) -> Result<()> {
    let tmp = path.with_extension("refract-tmp");
    doc.save(&tmp).map_err(|e| Error::other(format!("could not write the PDF: {e}")))?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok(())
}

pub fn write(path: &Path, changes: &BTreeMap<String, Option<String>>) -> Result<()> {
    let mut doc = load(path)?;
    let id = match info_id(&doc) {
        Some(id) => id,
        None => {
            let id = doc.add_object(Dictionary::new());
            doc.trailer.set("Info", Object::Reference(id));
            id
        }
    };
    // A direct dictionary in the trailer is moved into an object so one code path edits it.
    let dict = match doc.get_dictionary_mut(id) {
        Ok(d) => d,
        Err(e) => return Err(Error::other(format!("the PDF's info dictionary is damaged: {e}"))),
    };
    for (key, value) in changes {
        let Some((_, _, entry, kind)) = FIELDS.iter().find(|f| f.0 == key) else { continue };
        let v = value.as_deref().map(str::trim).filter(|v| !v.is_empty());
        match v {
            None => {
                dict.remove(entry.as_bytes());
            }
            Some(v) => {
                let obj = if *kind == FieldKind::Datetime { encode(&dates::to_pdf(v)?) } else { encode(v) };
                dict.set(entry.as_bytes().to_vec(), obj);
            }
        }
    }
    save(doc, path)
}

pub fn strip(path: &Path, opts: &StripOptions) -> Result<StripReport> {
    let mut report = StripReport::default();
    if opts.gps_only {
        return Ok(report);
    }
    let mut doc = load(path)?;
    let has_info = info_dict(&doc).is_some_and(|d| !d.is_empty());
    if has_info {
        if let Some(id) = info_id(&doc) {
            doc.delete_object(id);
        }
        doc.trailer.remove(b"Info");
        report.push("document info");
    }
    let meta = doc.catalog().ok().and_then(|c| c.get(b"Metadata").ok()).cloned();
    if let Some(m) = meta {
        if let Ok(id) = m.as_reference() {
            doc.delete_object(id);
        }
        if let Ok(c) = doc.catalog_mut() {
            c.remove(b"Metadata");
        }
        report.push("XMP");
    }
    if !report.is_empty() {
        save(doc, path)?;
    }
    Ok(report)
}
