//! In-process data, spreadsheet, document-text, archive, subtitle, font and 3D backends.
#![allow(clippy::collapsible_if, clippy::ptr_arg, clippy::manual_is_multiple_of, clippy::chunks_exact_to_as_chunks)]

mod archive;
mod data;
mod font;
mod mesh;
mod subtitle;
mod table;
mod text;
mod util;

use refract_core::BackendRef;
use std::sync::Arc;

/// All backends provided by this crate.
pub fn backends() -> Vec<BackendRef> {
    vec![
        Arc::new(data::NativeData),
        Arc::new(table::NativeTable),
        Arc::new(text::NativeText),
        Arc::new(archive::NativeArchive),
        Arc::new(subtitle::NativeSubtitle),
        Arc::new(font::NativeFont),
        Arc::new(mesh::Native3d),
    ]
}

#[cfg(test)]
mod tests;
