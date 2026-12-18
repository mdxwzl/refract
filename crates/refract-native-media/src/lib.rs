//! In-process image, vector, PDF and audio backends for refract.

mod audio;
pub mod edit;
mod image_backend;
pub mod imgio;
pub mod pdf;
pub use pdf::image_to_pdf;
mod svg;
mod util;

#[cfg(test)]
mod tests;

use refract_core::BackendRef;
use std::sync::Arc;

/// All backends provided by this crate.
pub fn backends() -> Vec<BackendRef> {
    vec![
        Arc::new(image_backend::NativeImage),
        Arc::new(svg::NativeSvg),
        Arc::new(pdf::ImagesToPdf),
        Arc::new(pdf::PdfiumPages),
        Arc::new(pdf::PdfText),
        Arc::new(audio::NativeAudio),
    ]
}
