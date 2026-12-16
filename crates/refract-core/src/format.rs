use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use crate::formats_table::FORMATS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Image,
    Vector,
    Audio,
    Video,
    Document,
    Spreadsheet,
    Presentation,
    Ebook,
    Archive,
    Data,
    Subtitle,
    Font,
    Model3d,
}

impl Category {
    pub const ALL: [Category; 13] = [
        Category::Image,
        Category::Vector,
        Category::Audio,
        Category::Video,
        Category::Document,
        Category::Spreadsheet,
        Category::Presentation,
        Category::Ebook,
        Category::Archive,
        Category::Data,
        Category::Subtitle,
        Category::Font,
        Category::Model3d,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Image => "Image",
            Category::Vector => "Vector",
            Category::Audio => "Audio",
            Category::Video => "Video",
            Category::Document => "Document",
            Category::Spreadsheet => "Spreadsheet",
            Category::Presentation => "Presentation",
            Category::Ebook => "Ebook",
            Category::Archive => "Archive",
            Category::Data => "Data",
            Category::Subtitle => "Subtitle",
            Category::Font => "Font",
            Category::Model3d => "3D Model",
        }
    }
}

/// A file format. `id` is the canonical short name used everywhere
/// (CLI `--to`, graph nodes, GUI); it is always lowercase and usually
/// equals the primary extension.
#[derive(Debug, Clone, Serialize)]
pub struct Format {
    pub id: &'static str,
    pub name: &'static str,
    pub category: Category,
    /// Extensions without the dot, primary first. May contain dots (`tar.gz`).
    pub extensions: &'static [&'static str],
    pub mime: &'static str,
}

impl Format {
    pub fn primary_ext(&self) -> &'static str {
        self.extensions.first().copied().unwrap_or(self.id)
    }
}

impl PartialEq for Format {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for Format {}

struct Index {
    by_id: HashMap<&'static str, &'static Format>,
    by_ext: HashMap<String, &'static Format>,
}

fn index() -> &'static Index {
    static INDEX: OnceLock<Index> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut by_id = HashMap::new();
        let mut by_ext = HashMap::new();
        for f in FORMATS {
            let prev = by_id.insert(f.id, f);
            debug_assert!(prev.is_none(), "duplicate format id {}", f.id);
            for e in f.extensions {
                // first registration of an extension wins
                by_ext.entry(e.to_string()).or_insert(f);
            }
        }
        Index { by_id, by_ext }
    })
}

/// All registered formats.
pub fn all() -> &'static [Format] {
    FORMATS
}

/// Look up by canonical id (case-insensitive) or, failing that, by extension.
/// Accepts a leading dot: `.PNG` works.
pub fn get(id_or_ext: &str) -> Option<&'static Format> {
    let key = id_or_ext.trim().trim_start_matches('.').to_ascii_lowercase();
    let idx = index();
    idx.by_id
        .get(key.as_str())
        .copied()
        .or_else(|| idx.by_ext.get(&key).copied())
        .or_else(|| alias(&key).and_then(|a| idx.by_id.get(a).copied()))
}

/// Like [`get`] but returns an error.
pub fn require(id_or_ext: &str) -> crate::Result<&'static Format> {
    get(id_or_ext).ok_or_else(|| crate::Error::UnknownFormat(id_or_ext.to_string()))
}

fn alias(key: &str) -> Option<&'static str> {
    Some(match key {
        "jpeg" | "jpe" | "jfif" => "jpg",
        "tif" => "tiff",
        "htm" | "xhtml" => "html",
        "yml" => "yaml",
        "markdown" => "md",
        "heif" => "heic",
        "mpg" => "mpeg",
        "aif" => "aiff",
        "text" => "txt",
        "ndjson" => "jsonl",
        "tgz" => "tar.gz",
        "tbz2" | "tbz" => "tar.bz2",
        "txz" => "tar.xz",
        "latex" => "tex",
        _ => return None,
    })
}

/// Guess a format from a path's extension (handles double extensions like `.tar.gz`).
pub fn from_path(path: &Path) -> Option<&'static Format> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    // try longest multi-part extension first: "a.tar.gz" -> "tar.gz" -> "gz"
    let parts: Vec<&str> = name.split('.').collect();
    if parts.len() < 2 {
        return None;
    }
    for start in 1..parts.len() {
        let ext = parts[start..].join(".");
        if let Some(f) = index().by_ext.get(&ext) {
            return Some(f);
        }
        if let Some(f) = alias(&ext).and_then(|a| index().by_id.get(a)) {
            return Some(f);
        }
    }
    None
}

/// Formats grouped by category, in display order.
pub fn by_category() -> Vec<(Category, Vec<&'static Format>)> {
    Category::ALL
        .iter()
        .map(|c| (*c, FORMATS.iter().filter(|f| f.category == *c).collect()))
        .filter(|(_, v): &(Category, Vec<&Format>)| !v.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookups() {
        assert_eq!(get("PNG").unwrap().id, "png");
        assert_eq!(get(".jpeg").unwrap().id, "jpg");
        assert_eq!(get("yml").unwrap().id, "yaml");
        assert_eq!(from_path(Path::new("a/b.TAR.GZ")).unwrap().id, "tar.gz");
        assert_eq!(from_path(Path::new("x.gz")).unwrap().id, "gz");
        assert!(get("nope").is_none());
    }

    #[test]
    fn ids_unique_and_lowercase() {
        let mut seen = std::collections::HashSet::new();
        for f in all() {
            assert!(seen.insert(f.id), "dup {}", f.id);
            assert_eq!(f.id, f.id.to_ascii_lowercase());
            assert!(!f.extensions.is_empty(), "{} has no ext", f.id);
        }
    }
}
