//! PDF tools on top of `lopdf` (pure Rust): merge PDFs and images, split, extract / delete / rotate pages,
//! plus OCR through Ghostscript + Tesseract (see [`ocr`]).
//!
//! Page numbers are 1-based. Page lists come from [`parse_pages`] (`"1-3,5,7-"`).

mod ocr;
mod ops;
mod pages;

pub use ocr::{OcrOptions, ocr, tesseract_langs};
pub use ops::{
    MergeOptions, PageFit, PdfInfo, SplitMode, delete_pages, extract_pages, info, merge, page_count, rotate, split,
};
pub use pages::{format_pages, parse_groups, parse_pages};

use std::path::{Path, PathBuf};

/// `<stem><suffix>.pdf` next to `input` (or in `dir`), made unique so nothing is overwritten.
pub fn derived_output(input: &Path, suffix: &str, dir: Option<&Path>) -> PathBuf {
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into());
    let dir = dir.map(Path::to_path_buf).or_else(|| input.parent().map(Path::to_path_buf)).unwrap_or_default();
    refract_core::unique_path(&dir.join(format!("{stem}{suffix}.pdf")))
}

/// Page list as used in file names: `1-3,8` -> `1-3_8`.
pub fn pages_slug(pages: &[u32]) -> String {
    format_pages(pages).replace(',', "_")
}
