//! View, edit and strip file metadata with one format-independent model.
//!
//! * [`read`] returns groups of fields (File, Photo, Audio, Video, Document) the UI can render generically.
//! * [`write`] applies [`Changes`] in place (keys are the `Field::key`s; `None` removes a value).
//! * [`strip`] removes metadata (EXIF/GPS/XMP/IPTC, audio tags, video global tags, PDF info).
//!
//! Dates are local "YYYY-MM-DD HH:MM:SS" strings. Writing keeps the file's own times unless the
//! changes set them.

mod audio;
pub mod dates;
pub mod fstime;
mod pdf;
mod photo;
mod video;

use refract_core::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    Text,
    Datetime,
    Number,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub key: String,
    pub label: String,
    pub value: Option<String>,
    pub editable: bool,
    pub kind: FieldKind,
}

impl Field {
    pub(crate) fn new(key: &str, label: &str, kind: FieldKind, value: Option<String>, editable: bool) -> Self {
        Field { key: key.into(), label: label.into(), value, editable, kind }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    /// `file`, `photo`, `audio`, `video` or `document`.
    pub id: String,
    pub label: String,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub path: String,
    /// `photo`, `audio`, `video`, `document` or `other`.
    pub kind: String,
    pub groups: Vec<Group>,
}

impl Meta {
    pub fn field(&self, key: &str) -> Option<&Field> {
        self.groups.iter().flat_map(|g| &g.fields).find(|f| f.key == key)
    }
    pub fn value(&self, key: &str) -> Option<&str> {
        self.field(key).and_then(|f| f.value.as_deref())
    }
}

/// What to change. A key with `None` removes (clears) the value.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Changes {
    #[serde(default)]
    pub set: BTreeMap<String, Option<String>>,
    /// Set every date of the file (file times plus the format's own date) to this value.
    #[serde(default, rename = "allDates")]
    pub all_dates: Option<String>,
}

impl Changes {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set(&mut self, key: &str, value: &str) -> &mut Self {
        self.set.insert(key.into(), Some(value.into()));
        self
    }
    pub fn remove(&mut self, key: &str) -> &mut Self {
        self.set.insert(key.into(), None);
        self
    }
    /// Set the file's created+modified times and the format's internal date(s) in one go.
    pub fn set_all_dates(&mut self, datetime: &str) -> &mut Self {
        self.all_dates = Some(datetime.into());
        self
    }
    pub fn is_empty(&self) -> bool {
        self.set.is_empty() && self.all_dates.is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StripOptions {
    /// Remove only the location (GPS).
    pub gps_only: bool,
    /// Images: keep the orientation tag so the photo is not shown rotated.
    pub keep_orientation: bool,
    /// Audio: keep the cover art.
    pub keep_cover: bool,
}

impl Default for StripOptions {
    fn default() -> Self {
        StripOptions { gps_only: false, keep_orientation: true, keep_cover: false }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StripReport {
    /// What was removed, e.g. `EXIF`, `GPS`, `XMP`, `IPTC`, `tags`, `cover`.
    pub removed: Vec<String>,
}

impl StripReport {
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty()
    }
    pub fn summary(&self) -> String {
        self.removed.join(", ")
    }
    pub(crate) fn push(&mut self, what: &str) {
        if !self.removed.iter().any(|r| r == what) {
            self.removed.push(what.into());
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Photo,
    Audio,
    Video,
    Pdf,
    Other,
}

impl Kind {
    pub fn of(path: &Path) -> Kind {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "jpg" | "jpeg" | "jpe" | "png" | "webp" | "tif" | "tiff" | "heic" | "heif" | "avif" => Kind::Photo,
            "mp3" | "flac" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "wav" | "aif" | "aiff" | "wv" | "ape" => {
                Kind::Audio
            }
            "mp4" | "m4v" | "mov" | "mkv" | "webm" => Kind::Video,
            "pdf" => Kind::Pdf,
            _ => Kind::Other,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Kind::Photo => "photo",
            Kind::Audio => "audio",
            Kind::Video => "video",
            Kind::Pdf => "document",
            Kind::Other => "other",
        }
    }
    /// Keys of the format's own fields.
    fn keys(self) -> &'static [&'static str] {
        match self {
            Kind::Photo => photo::KEYS,
            Kind::Audio => audio::KEYS,
            Kind::Video => video::KEYS,
            Kind::Pdf => pdf::KEYS,
            Kind::Other => &[],
        }
    }
    /// Internal date keys that "set all dates" fills.
    fn date_keys(self) -> &'static [&'static str] {
        match self {
            Kind::Photo => &["date-taken", "date-digitized"],
            Kind::Audio => &["date"],
            Kind::Video => &["creation-time"],
            Kind::Pdf => &["creation-date", "mod-date"],
            Kind::Other => &[],
        }
    }
}

const FILE_KEYS: [&str; 3] = ["created", "modified", "accessed"];

fn check_file(path: &Path) -> Result<()> {
    if !path.is_file() {
        return Err(Error::other(format!("'{}' is not a file", path.display())));
    }
    Ok(())
}

fn file_group(path: &Path) -> Group {
    use FieldKind::Datetime;
    let t = fstime::get(path);
    let f = |k: &str, l: &str, v: Option<std::time::SystemTime>, editable: bool| {
        Field::new(k, l, Datetime, v.map(|t| dates::fmt(dates::from_system(t))), editable)
    };
    Group {
        id: "file".into(),
        label: "File".into(),
        fields: vec![
            f("created", "Created", t.created, fstime::CAN_SET_CREATED),
            f("modified", "Modified", t.modified, true),
            f("accessed", "Accessed", t.accessed, true),
        ],
    }
}

/// Read every metadata field of a file.
pub fn read(path: &Path) -> Result<Meta> {
    check_file(path)?;
    let kind = Kind::of(path);
    let mut groups = vec![file_group(path)];
    match kind {
        Kind::Photo => groups.push(photo::read(path)),
        Kind::Audio => groups.push(audio::read(path)?),
        Kind::Video => groups.push(video::read(path)?),
        Kind::Pdf => groups.push(pdf::read(path)?),
        Kind::Other => {}
    }
    Ok(Meta { path: path.to_string_lossy().into_owned(), kind: kind.name().into(), groups })
}

/// Apply changes in place. Keys that don't exist for this kind of file are an error.
pub fn write(path: &Path, changes: &Changes) -> Result<()> {
    check_file(path)?;
    let kind = Kind::of(path);
    let mut set = changes.set.clone();
    if let Some(dt) = &changes.all_dates {
        dates::parse(dt)?;
        for k in kind.date_keys() {
            set.entry((*k).into()).or_insert_with(|| Some(dt.clone()));
        }
        set.entry("modified".into()).or_insert_with(|| Some(dt.clone()));
        if fstime::CAN_SET_CREATED {
            set.entry("created".into()).or_insert_with(|| Some(dt.clone()));
        }
    }
    let mut inner = BTreeMap::new();
    let mut times = fstime::Times::default();
    for (k, v) in set {
        if FILE_KEYS.contains(&k.as_str()) {
            let Some(v) = v else { return Err(Error::other(format!("the {k} time cannot be removed"))) };
            let t = dates::to_system(dates::parse(&v)?)?;
            match k.as_str() {
                "created" if !fstime::CAN_SET_CREATED => {
                    return Err(Error::Unsupported("the creation time cannot be changed on this system".into()));
                }
                "created" => times.created = Some(t),
                "modified" => times.modified = Some(t),
                _ => times.accessed = Some(t),
            }
        } else if kind.keys().contains(&k.as_str()) {
            inner.insert(k, v);
        } else {
            return Err(Error::Unsupported(format!("'{k}' is not a field of this {} file", kind.name())));
        }
    }
    let before = fstime::get(path);
    if !inner.is_empty() {
        match kind {
            Kind::Photo => photo::write(path, &inner)?,
            Kind::Audio => audio::write(path, &inner)?,
            Kind::Video => video::write(path, &inner)?,
            Kind::Pdf => pdf::write(path, &inner)?,
            Kind::Other => {}
        }
    }
    // Editing rewrites the file; keep its times unless the user set them.
    let restore = fstime::Times {
        created: times.created.or(before.created).filter(|_| fstime::CAN_SET_CREATED),
        modified: times.modified.or(before.modified),
        accessed: times.accessed.or(before.accessed),
    };
    fstime::set(path, &restore)?;
    Ok(())
}

/// Remove metadata in place. Returns what was removed (empty when there was nothing to remove).
pub fn strip(path: &Path, opts: &StripOptions) -> Result<StripReport> {
    check_file(path)?;
    let before = fstime::get(path);
    let report = match Kind::of(path) {
        Kind::Photo => photo::strip(path, opts)?,
        Kind::Audio => audio::strip(path, opts)?,
        Kind::Video => video::strip(path, opts)?,
        Kind::Pdf => pdf::strip(path, opts)?,
        Kind::Other => return Err(Error::Unsupported("no metadata can be removed from this kind of file".into())),
    };
    if !report.is_empty() {
        let restore = fstime::Times {
            created: before.created.filter(|_| fstime::CAN_SET_CREATED),
            modified: before.modified,
            accessed: before.accessed,
        };
        fstime::set(path, &restore)?;
    }
    Ok(report)
}

/// Whether [`strip`] with `gps_only` does anything for this file (images).
pub fn has_location_support(path: &Path) -> bool {
    matches!(Kind::of(path), Kind::Photo | Kind::Video)
}

#[cfg(test)]
mod tests;
