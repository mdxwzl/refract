//! Audio tags via lofty (ID3, Vorbis comments, MP4 ilst, RIFF INFO, ...).

use crate::{Field, FieldKind, Group, StripOptions, StripReport};
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFile, TaggedFileExt};
use lofty::tag::{ItemKey, Tag, TagExt};
use refract_core::{Error, Result};
use std::collections::BTreeMap;
use std::path::Path;

pub const KEYS: &[&str] = &["title", "artist", "album", "album-artist", "date", "track", "genre", "comment", "cover"];

const TEXT_KEYS: &[(&str, ItemKey)] = &[
    ("title", ItemKey::TrackTitle),
    ("artist", ItemKey::TrackArtist),
    ("album", ItemKey::AlbumTitle),
    ("album-artist", ItemKey::AlbumArtist),
    ("track", ItemKey::TrackNumber),
    ("genre", ItemKey::Genre),
    ("comment", ItemKey::Comment),
];

fn open(path: &Path) -> Result<TaggedFile> {
    lofty::read_from_path(path).map_err(|e| Error::other(format!("could not read the audio tags: {e}")))
}

fn tag_of(f: &TaggedFile) -> Option<&Tag> {
    f.primary_tag().or_else(|| f.first_tag())
}

fn text(tag: Option<&Tag>, key: ItemKey) -> Option<String> {
    tag.and_then(|t| t.get_string(key)).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub fn read(path: &Path) -> Result<Group> {
    let f = open(path)?;
    let tag = tag_of(&f);
    let date = text(tag, ItemKey::RecordingDate).or_else(|| text(tag, ItemKey::Year));
    let covers = tag.map_or(0, lofty::tag::Tag::picture_count);
    use FieldKind::*;
    let mut fields: Vec<Field> = Vec::new();
    for (key, label, ik) in [
        ("title", "Title", ItemKey::TrackTitle),
        ("artist", "Artist", ItemKey::TrackArtist),
        ("album", "Album", ItemKey::AlbumTitle),
        ("album-artist", "Album artist", ItemKey::AlbumArtist),
    ] {
        fields.push(Field::new(key, label, Text, text(tag, ik), true));
    }
    fields.push(Field::new("date", "Year / date", Text, date, true));
    fields.push(Field::new("track", "Track", Text, text(tag, ItemKey::TrackNumber), true));
    fields.push(Field::new("genre", "Genre", Text, text(tag, ItemKey::Genre), true));
    fields.push(Field::new("comment", "Comment", Text, text(tag, ItemKey::Comment), true));
    let cover = match covers {
        0 => None,
        1 => Some("present".to_string()),
        n => Some(format!("present ({n})")),
    };
    // The cover can only be removed, not edited, so it is shown as a read-only value
    // that the UI offers to clear.
    fields.push(Field::new("cover", "Cover art", Text, cover, covers > 0));
    Ok(Group { id: "audio".into(), label: "Audio".into(), fields })
}

pub fn write(path: &Path, changes: &BTreeMap<String, Option<String>>) -> Result<()> {
    let mut f = open(path)?;
    if f.primary_tag().is_none() && f.first_tag().is_none() {
        let tt = f.primary_tag_type();
        f.insert_tag(Tag::new(tt));
    }
    let primary = f.primary_tag_type();
    let tag = if f.tag(primary).is_some() { f.tag_mut(primary) } else { f.first_tag_mut() }
        .ok_or_else(|| Error::Unsupported("this audio format cannot hold tags".into()))?;
    for (key, value) in changes {
        let v = value.as_deref().map(str::trim).filter(|v| !v.is_empty());
        if key == "cover" {
            if v.is_none() {
                while tag.picture_count() > 0 {
                    tag.remove_picture(0);
                }
            }
            continue;
        }
        let keys: Vec<ItemKey> = if key == "date" {
            vec![ItemKey::RecordingDate]
        } else {
            TEXT_KEYS.iter().filter(|(k, _)| k == key).map(|(_, ik)| *ik).collect()
        };
        for ik in keys {
            match v {
                Some(v) => {
                    if !tag.insert_text(ik, v.to_string()) {
                        return Err(Error::other(format!("'{v}' is not a valid value for {key}")));
                    }
                }
                None => {
                    tag.remove_key(ik);
                    if key == "date" {
                        tag.remove_key(ItemKey::Year);
                    }
                }
            }
        }
    }
    f.save_to_path(path, WriteOptions::default())
        .map_err(|e| Error::other(format!("could not write the audio tags: {e}")))
}

pub fn strip(path: &Path, opts: &StripOptions) -> Result<StripReport> {
    let mut report = StripReport::default();
    if opts.gps_only {
        return Ok(report);
    }
    let f = open(path)?;
    let mut covers = Vec::new();
    let mut had_cover = false;
    let mut types = Vec::new();
    for t in f.tags() {
        if !t.is_empty() {
            report.push("tags");
        }
        if t.picture_count() > 0 {
            had_cover = true;
            if opts.keep_cover {
                covers.extend(t.pictures().iter().cloned());
            }
        }
        types.push(t.tag_type());
    }
    if types.is_empty() {
        return Ok(report);
    }
    if had_cover && !opts.keep_cover {
        report.push("cover");
    }
    let wo = WriteOptions::default();
    for t in types {
        t.remove_from_path(path, wo).map_err(|e| Error::other(format!("could not remove the audio tags: {e}")))?;
    }
    if !covers.is_empty() {
        let mut f = open(path)?;
        let tt = f.primary_tag_type();
        let mut tag = Tag::new(tt);
        for p in covers {
            tag.push_picture(p);
        }
        f.insert_tag(tag);
        f.save_to_path(path, wo).map_err(|e| Error::other(format!("could not keep the cover: {e}")))?;
    }
    Ok(report)
}
