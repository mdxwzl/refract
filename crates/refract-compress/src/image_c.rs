use crate::file_len;
use image::DynamicImage;
use refract_core::{Error, Options, Result};
use refract_native_media::imgio;
use std::path::Path;

pub fn describe(id: &str, level: u8) -> String {
    if id == "png" {
        return match crate::png_colors(level) {
            None => "Lossless optimisation, no visible change".into(),
            Some(c) => format!("Palette of {c} colors"),
        };
    }
    format!("Quality {}", crate::image_quality(level))
}

pub fn compress(input: &Path, output: &Path, id: &str, level: u8) -> Result<()> {
    let img = imgio::load(input, id)?;
    encode(img, id, level, output)
}

/// Encode `img` as `id` at `level` into `out`.
fn encode(img: DynamicImage, id: &str, level: u8, out: &Path) -> Result<()> {
    if id != "png" {
        let o = Options::new().with("quality", crate::image_quality(level).to_string());
        return imgio::save(img, id, out, &o);
    }
    let img = match crate::png_colors(level) {
        Some(colors) => quantize(&img, colors)?,
        None => img,
    };
    let plain = out.with_extension("plain.png");
    imgio::save(img, "png", &plain, &Options::new())?;
    let bytes = std::fs::read(&plain)?;
    let _ = std::fs::remove_file(&plain);
    let opts = oxipng::Options::from_preset(2);
    let smaller = oxipng::optimize_from_memory(&bytes, &opts).map_err(Error::other)?;
    std::fs::write(out, if smaller.len() < bytes.len() { smaller } else { bytes })?;
    Ok(())
}

/// Reduce to at most `colors` colors (with dithering) and return the remapped RGBA image.
fn quantize(img: &DynamicImage, colors: u32) -> Result<DynamicImage> {
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    let px: Vec<imagequant::RGBA> = rgba.pixels().map(|p| imagequant::RGBA::new(p[0], p[1], p[2], p[3])).collect();
    let mut attr = imagequant::new();
    attr.set_max_colors(colors).map_err(Error::other)?;
    attr.set_quality(0, 90).map_err(Error::other)?;
    let mut qi = attr.new_image(px, w, h, 0.0).map_err(Error::other)?;
    let mut res = attr.quantize(&mut qi).map_err(Error::other)?;
    res.set_dithering_level(1.0).map_err(Error::other)?;
    let (palette, indices) = res.remapped(&mut qi).map_err(Error::other)?;
    let mut out = Vec::with_capacity(indices.len() * 4);
    for i in indices {
        let c = palette[i as usize];
        out.extend_from_slice(&[c.r, c.g, c.b, c.a]);
    }
    image::RgbaImage::from_raw(w as u32, h as u32, out)
        .map(DynamicImage::ImageRgba8)
        .ok_or_else(|| Error::other("quantizer returned a malformed buffer"))
}

/// Pixel budget for estimates; larger images are downscaled and the size scaled back up.
const SAMPLE_PIXELS: u64 = 3_000_000;

pub fn estimate(input: &Path, out: &Path, id: &str, level: u8) -> Result<u64> {
    let img = imgio::load(input, id)?;
    let px = img.width() as u64 * img.height() as u64;
    if px <= SAMPLE_PIXELS {
        encode(img, id, level, out)?;
        return file_len(out);
    }
    let f = (SAMPLE_PIXELS as f64 / px as f64).sqrt();
    let small = img.resize_exact(
        ((img.width() as f64 * f) as u32).max(1),
        ((img.height() as f64 * f) as u32).max(1),
        image::imageops::FilterType::Triangle,
    );
    encode(small, id, level, out)?;
    Ok((file_len(out)? as f64 * px as f64 / SAMPLE_PIXELS as f64) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noisy(w: u32, h: u32) -> DynamicImage {
        let mut s = 12345u32;
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(w, h, |x, y| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = (s >> 24) as u8 / 8;
            image::Rgb([(x as u8).wrapping_add(n), (y as u8).wrapping_add(n), (x as u8 ^ y as u8).wrapping_add(n)])
        }))
    }

    #[test]
    fn jpg_gets_smaller_with_level() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.jpg"), dir.path().join("b.jpg"));
        encode(noisy(200, 200), "jpg", 0, &a).unwrap();
        encode(noisy(200, 200), "jpg", 100, &b).unwrap();
        assert!(file_len(&b).unwrap() < file_len(&a).unwrap());
    }

    #[test]
    fn png_quantize_shrinks() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.png"), dir.path().join("b.png"));
        encode(noisy(128, 128), "png", 0, &a).unwrap();
        encode(noisy(128, 128), "png", 100, &b).unwrap();
        assert!(file_len(&b).unwrap() < file_len(&a).unwrap());
        // still a valid image
        assert!(image::open(&b).is_ok());
    }
}
