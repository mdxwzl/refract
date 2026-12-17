//! Backends that drive external command-line tools (FFmpeg, LibreOffice,
//! Pandoc, Calibre, Ghostscript, Inkscape, ImageMagick, 7-Zip, Tesseract, Whisper).
//!
//! Every backend discovers its tool through [`refract_core::tools`], never spawns a
//! shell, and builds its argument vector in a pure `build_args` function so the
//! command line can be unit-tested without the tool being installed.

use refract_core::{Availability, BackendRef, Error, Result, tools};
use std::path::{Path, PathBuf};

pub mod download;
pub mod install;
pub mod sites;
pub mod update;

mod calibre;
mod ffmpeg;
pub use ffmpeg::{has_encoder, probe_duration, run_ffmpeg, run_ffmpeg_in};
pub mod audio_tools;
mod ghostscript;
mod imagemagick;
mod inkscape;
mod libreoffice;
mod pandoc;
mod sevenzip;
mod tesseract;
pub mod video_tools;
pub mod whisper;

/// All backends provided by this crate.
pub fn backends() -> Vec<BackendRef> {
    use std::sync::Arc;
    vec![
        Arc::new(ffmpeg::Ffmpeg),
        Arc::new(libreoffice::LibreOffice),
        Arc::new(pandoc::Pandoc),
        Arc::new(calibre::Calibre),
        Arc::new(ghostscript::Ghostscript),
        Arc::new(inkscape::Inkscape),
        Arc::new(imagemagick::ImageMagick),
        Arc::new(sevenzip::SevenZip),
        Arc::new(tesseract::Tesseract),
        Arc::new(whisper::Whisper),
    ]
}

/// `Ready` when the tool is installed, otherwise `Missing` with an install hint.
pub(crate) fn availability(key: &str) -> Availability {
    if tools::find(key).is_some() {
        Availability::Ready
    } else {
        Availability::Missing {
            tool: tools::info(key).map(|t| t.name.to_string()).unwrap_or_else(|| key.to_string()),
            hint: tools::install_hint(key),
        }
    }
}

/// Path of an installed tool or a descriptive error.
pub(crate) fn tool_path(key: &str) -> Result<PathBuf> {
    tools::find(key).ok_or_else(|| {
        let name = tools::info(key).map(|t| t.name).unwrap_or(key);
        Error::tool(name, format!("is not installed. {}", tools::install_hint(key)))
    })
}

/// Move a file, falling back to copy + delete across volumes.
pub(crate) fn move_file(src: &Path, dst: &Path) -> Result<()> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if dst.exists() {
        let _ = std::fs::remove_file(dst);
    }
    if std::fs::rename(src, dst).is_err() {
        std::fs::copy(src, dst)?;
        let _ = std::fs::remove_file(src);
    }
    Ok(())
}

/// Last `n` non-empty lines of some tool output, joined with newlines.
pub(crate) fn tail_lines(text: &str, n: usize) -> String {
    let v: Vec<&str> = text.lines().rev().filter(|l| !l.trim().is_empty()).take(n).collect();
    v.into_iter().rev().collect::<Vec<_>>().join("\n")
}

/// Non-empty trimmed string option.
pub(crate) fn opt_str<'a>(o: &'a refract_core::Options, key: &str) -> Option<&'a str> {
    o.str(key).map(str::trim).filter(|s| !s.is_empty())
}

/// Accepts `192k`, `1.5M`, `128000`; rejects anything that could be read as a flag.
pub(crate) fn valid_rate(s: &str) -> bool {
    let t = s.trim();
    let digits = t.trim_end_matches(['k', 'K', 'm', 'M']);
    !digits.is_empty() && t.len() - digits.len() <= 1 && digits.parse::<f64>().map(|v| v > 0.0).unwrap_or(false)
}

/// Make `refract_core::Edge`s for every `from × to` pair (no identity).
pub(crate) fn matrix(from: &[&'static str], to: &[&'static str], cost: u32) -> Vec<refract_core::Edge> {
    refract_core::edges_matrix(from, to, cost)
}

#[cfg(test)]
pub(crate) mod testutil {
    use refract_core::Backend;

    /// Every edge must reference a canonical format id.
    pub fn assert_edges_known(b: &dyn Backend) {
        let edges = b.edges();
        assert!(!edges.is_empty(), "{} has no edges", b.id());
        for e in &edges {
            for id in [e.from, e.to] {
                let f = refract_core::format::get(id).unwrap_or_else(|| panic!("{}: unknown format '{id}'", b.id()));
                assert_eq!(f.id, id, "{}: '{id}' is not a canonical id", b.id());
            }
            assert_ne!(e.from, e.to, "{}: identity edge {}", b.id(), e.from);
        }
        let mut seen = std::collections::HashSet::new();
        for e in &edges {
            assert!(seen.insert((e.from, e.to)), "{}: duplicate edge {} -> {}", b.id(), e.from, e.to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates() {
        assert!(valid_rate("192k"));
        assert!(valid_rate("1.5M"));
        assert!(valid_rate("128000"));
        assert!(!valid_rate("-b"));
        assert!(!valid_rate("k"));
        assert!(!valid_rate("12kk"));
        assert!(!valid_rate(""));
    }

    #[test]
    fn all_backends_have_unique_ids_and_known_edges() {
        let bs = backends();
        let mut ids = std::collections::HashSet::new();
        for b in &bs {
            assert!(ids.insert(b.id()), "duplicate id {}", b.id());
            testutil::assert_edges_known(b.as_ref());
        }
        assert_eq!(bs.len(), 10);
    }
}
