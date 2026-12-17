//! Text recognition through the OCR engine that ships with Windows (Windows.Media.Ocr).

use image::DynamicImage;

#[cfg(windows)]
pub fn recognize(img: &DynamicImage) -> Result<String, String> {
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;

    let err = |e: windows::core::Error| e.message().to_string();
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| "Text recognition is not available: no OCR language is installed in Windows".to_string())?;
    let max = OcrEngine::MaxImageDimension().map_err(err)?.max(1);
    // small text is recognised far better when it is a few dozen pixels high, so tiny selections are enlarged
    let (w, h) = (img.width().max(1), img.height().max(1));
    let up = (600.0 / w.max(h) as f32).clamp(1.0, 3.0);
    let down = max as f32 / (w as f32 * up).max(h as f32 * up);
    let k = up * down.min(1.0);
    let img = if (k - 1.0).abs() > 0.01 {
        img.resize_exact(
            ((w as f32 * k) as u32).max(1),
            ((h as f32 * k) as u32).max(1),
            image::imageops::FilterType::CatmullRom,
        )
    } else {
        img.clone()
    };
    let mut px = img.to_rgba8();
    // flatten transparency onto white (OCR sees transparent pixels as black)
    for p in px.pixels_mut() {
        let a = p[3] as u32;
        if a < 255 {
            for c in 0..3 {
                p[c] = ((p[c] as u32 * a + 255 * (255 - a)) / 255) as u8;
            }
            p[3] = 255;
        }
        p.0.swap(0, 2); // RGBA -> BGRA
    }
    let (w, h) = px.dimensions();
    let writer = DataWriter::new().map_err(err)?;
    writer.WriteBytes(px.as_raw()).map_err(err)?;
    let buf = writer.DetachBuffer().map_err(err)?;
    let bmp = SoftwareBitmap::CreateCopyFromBuffer(&buf, BitmapPixelFormat::Bgra8, w as i32, h as i32).map_err(err)?;
    let result = engine.RecognizeAsync(&bmp).map_err(err)?.join().map_err(err)?;
    let mut out = Vec::new();
    for line in result.Lines().map_err(err)? {
        out.push(line.Text().map_err(err)?.to_string());
    }
    Ok(out.join("\n"))
}

#[cfg(not(windows))]
pub fn recognize(_img: &DynamicImage) -> Result<String, String> {
    Err("Text recognition is only available on Windows for now".into())
}
