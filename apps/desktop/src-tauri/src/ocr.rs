//! Text recognition through the OCR engine that ships with the system: Windows.Media.Ocr or Apple's Vision.

use image::{DynamicImage, RgbaImage};

/// Largest side Vision gets to see; bigger pictures are scaled down (it finds no more text in them, only slower).
#[cfg(target_os = "macos")]
const VISION_MAX_SIDE: u32 = 8192;

/// The picture as the engines like it: at most `max` pixels per side, small ones enlarged, transparency on white.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn prepare(img: &DynamicImage, max: u32) -> RgbaImage {
    // small text is recognised far better when it is a few dozen pixels high, so tiny selections are enlarged
    let (w, h) = (img.width().max(1), img.height().max(1));
    let up = (600.0 / w.max(h) as f32).clamp(1.0, 3.0);
    let down = max.max(1) as f32 / (w as f32 * up).max(h as f32 * up);
    let k = up * down.min(1.0);
    let mut px = if (k - 1.0).abs() > 0.01 {
        let side = |v: u32| ((v as f32 * k) as u32).max(1);
        img.resize_exact(side(w), side(h), image::imageops::FilterType::CatmullRom).to_rgba8()
    } else {
        img.to_rgba8()
    };
    // flatten transparency onto white (OCR sees transparent pixels as black)
    for p in px.pixels_mut() {
        let a = p[3] as u32;
        if a < 255 {
            for c in 0..3 {
                p[c] = ((p[c] as u32 * a + 255 * (255 - a)) / 255) as u8;
            }
            p[3] = 255;
        }
    }
    px
}

#[cfg(windows)]
pub fn recognize(img: &DynamicImage) -> Result<String, String> {
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;

    let err = |e: windows::core::Error| e.message().clone();
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| "Text recognition is not available: no OCR language is installed in Windows".to_string())?;
    let mut px = prepare(img, OcrEngine::MaxImageDimension().map_err(err)?);
    for p in px.pixels_mut() {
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

#[cfg(target_os = "macos")]
pub fn recognize(img: &DynamicImage) -> Result<String, String> {
    use objc2::AnyThread;
    use objc2::rc::autoreleasepool;
    use objc2_foundation::{NSArray, NSData, NSDictionary};
    use objc2_vision::{VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel};

    let mut png = std::io::Cursor::new(Vec::new());
    prepare(img, VISION_MAX_SIDE).write_to(&mut png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    autoreleasepool(|_| {
        let request = VNRecognizeTextRequest::new();
        request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
        request.setUsesLanguageCorrection(true);
        request.setAutomaticallyDetectsLanguage(true);
        let handler = VNImageRequestHandler::initWithData_options(
            VNImageRequestHandler::alloc(),
            &NSData::with_bytes(png.get_ref()),
            &NSDictionary::new(),
        );
        let base: &VNRequest = &request;
        handler
            .performRequests_error(&NSArray::from_slice(&[base]))
            .map_err(|e| e.localizedDescription().to_string())?;
        let lines = request.results().map_or_else(Vec::new, |r| r.to_vec());
        let text: Vec<String> =
            lines.iter().filter_map(|l| Some(l.topCandidates(1).firstObject()?.string().to_string())).collect();
        Ok(text.join("\n"))
    })
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn recognize(_img: &DynamicImage) -> Result<String, String> {
    Err("Text recognition is only available on Windows and macOS for now".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_pictures_grow_and_big_ones_shrink() {
        let img = |w, h| DynamicImage::ImageRgba8(RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 0])));
        assert_eq!(prepare(&img(100, 50), 4000).dimensions(), (300, 150));
        assert_eq!(prepare(&img(300, 150), 4000).dimensions(), (600, 300));
        assert_eq!(prepare(&img(2000, 1000), 500).dimensions(), (500, 250));
        // transparent becomes white
        assert_eq!(prepare(&img(700, 700), 4000).get_pixel(5, 5).0, [255, 255, 255, 255]);
    }

    /// Reads a rendered word with the real engine.
    #[cfg(target_os = "macos")]
    #[test]
    fn vision_reads_text() {
        let img = image::load_from_memory(include_bytes!("../tests/ocr-sample.png")).unwrap();
        let text = recognize(&img).unwrap();
        assert!(text.contains("Hello Refract"), "{text:?}");
        assert!(text.contains("Größe 42"), "{text:?}");
    }
}
