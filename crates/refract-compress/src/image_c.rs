use crate::file_len;
use image::DynamicImage;
use image::imageops::FilterType;
use refract_core::{Error, Options, Result};
use refract_native_media::imgio;
use std::path::Path;

/// Format the output is written in (JPEGs can be converted to WebP/AVIF).
pub fn output_format(id: &str, o: &Options) -> String {
    match (id, o.str("convert-to")) {
        ("jpg", Some(t @ ("webp" | "avif"))) => t.to_string(),
        _ => id.to_string(),
    }
}

pub fn describe(id: &str, o: &Options) -> String {
    let mut parts = Vec::new();
    match id {
        "png" if o.str("mode") == Some("lossy") => {
            parts.push(format!("Palette of {} colors", o.i64_or("colors", 256)));
        }
        "png" => parts.push(format!("Lossless optimisation, level {}", o.i64_or("oxipng-level", 2))),
        "webp" if o.bool_or("lossless", false) => parts.push("Lossless".into()),
        _ => parts.push(format!("Quality {}", o.i64_or("quality", 75))),
    }
    let out = output_format(id, o);
    if out != id {
        parts.push(format!("as {}", out.to_uppercase()));
    }
    let (w, h) = (o.i64_or("max-width", 0), o.i64_or("max-height", 0));
    if w > 0 || h > 0 {
        parts.push(format!(
            "max {}x{}",
            if w > 0 { w.to_string() } else { "-".into() },
            if h > 0 { h.to_string() } else { "-".into() }
        ));
    }
    parts.join(", ")
}

/// Shrink to fit within `max-width` x `max-height` (0 = unlimited), never enlarging.
fn fit(img: DynamicImage, o: &Options) -> DynamicImage {
    let (mw, mh) = (o.i64_or("max-width", 0).max(0) as u32, o.i64_or("max-height", 0).max(0) as u32);
    let (w, h) = (img.width(), img.height());
    let fw = if mw > 0 { mw as f64 / w as f64 } else { f64::INFINITY };
    let fh = if mh > 0 { mh as f64 / h as f64 } else { f64::INFINITY };
    let f = fw.min(fh);
    if !f.is_finite() || f >= 1.0 {
        return img;
    }
    img.resize_exact(
        ((w as f64 * f).round() as u32).max(1),
        ((h as f64 * f).round() as u32).max(1),
        FilterType::Lanczos3,
    )
}

pub fn compress(input: &Path, output: &Path, id: &str, o: &Options) -> Result<()> {
    let img = fit(imgio::load(input, id)?, o);
    encode(&img, &output_format(id, o), o, output)
}

fn encode(img: &DynamicImage, out_id: &str, o: &Options, out: &Path) -> Result<()> {
    let quality = o.i64_or("quality", 75).clamp(1, 100);
    match out_id {
        "jpg" => encode_jpeg(img, o, quality as u8, out),
        "png" => encode_png(img, o, out),
        "webp" => {
            let (w, h) = (img.width(), img.height());
            if w > 16383 || h > 16383 {
                return Err(Error::other("WebP supports at most 16383 pixels per side"));
            }
            let rgba = img.to_rgba8();
            let mut cfg = webp::WebPConfig::new().map_err(|_| Error::other("could not initialise the WebP encoder"))?;
            cfg.lossless = o.bool_or("lossless", false) as i32;
            cfg.quality = quality as f32;
            cfg.method = o.i64_or("effort", 4).clamp(0, 6) as i32;
            let mem = webp::Encoder::from_rgba(rgba.as_raw(), w, h)
                .encode_advanced(&cfg)
                .map_err(|e| Error::Other(format!("WebP encoding failed: {e:?}")))?;
            std::fs::write(out, &*mem)?;
            Ok(())
        }
        other => {
            let opts =
                Options::new().with("quality", quality.to_string()).with("speed", o.i64_or("speed", 6).to_string());
            imgio::save(img.clone(), other, out, &opts)
        }
    }
}

fn encode_jpeg(img: &DynamicImage, o: &Options, quality: u8, out: &Path) -> Result<()> {
    use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
    let (w, h) = (img.width(), img.height());
    if w > 65535 || h > 65535 {
        return Err(Error::other("JPEG supports at most 65535 pixels per side"));
    }
    let rgb = imgio::flatten(img, None);
    let mut enc = Encoder::new_file(out, quality).map_err(Error::other)?;
    enc.set_progressive(o.bool_or("progressive", true));
    enc.set_sampling_factor(match o.str("subsampling") {
        Some("444") => SamplingFactor::F_1_1,
        Some("422") => SamplingFactor::F_2_1,
        _ => SamplingFactor::F_2_2,
    });
    enc.encode(rgb.as_raw(), w as u16, h as u16, ColorType::Rgb).map_err(Error::other)
}

fn encode_png(img: &DynamicImage, o: &Options, out: &Path) -> Result<()> {
    let img = if o.str("mode") == Some("lossy") {
        quantize(
            img,
            o.i64_or("colors", 256).clamp(2, 256) as u32,
            o.i64_or("dither", 100).clamp(0, 100) as f32 / 100.0,
        )?
    } else {
        img.clone()
    };
    let plain = out.with_extension("plain.png");
    imgio::save(img, "png", &plain, &Options::new())?;
    let bytes = std::fs::read(&plain)?;
    let _ = std::fs::remove_file(&plain);
    let opts = oxipng::Options::from_preset(o.i64_or("oxipng-level", 2).clamp(0, 6) as u8);
    let smaller = oxipng::optimize_from_memory(&bytes, &opts).map_err(Error::other)?;
    std::fs::write(out, if smaller.len() < bytes.len() { smaller } else { bytes })?;
    Ok(())
}

/// Reduce to at most `colors` colors and return the remapped RGBA image.
fn quantize(img: &DynamicImage, colors: u32, dither: f32) -> Result<DynamicImage> {
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    let px: Vec<imagequant::RGBA> = rgba.pixels().map(|p| imagequant::RGBA::new(p[0], p[1], p[2], p[3])).collect();
    let mut attr = imagequant::new();
    attr.set_max_colors(colors).map_err(Error::other)?;
    attr.set_quality(0, 90).map_err(Error::other)?;
    let mut qi = attr.new_image(px, w, h, 0.0).map_err(Error::other)?;
    let mut res = attr.quantize(&mut qi).map_err(Error::other)?;
    res.set_dithering_level(dither).map_err(Error::other)?;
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

pub fn estimate(input: &Path, out: &Path, id: &str, o: &Options) -> Result<u64> {
    let img = fit(imgio::load(input, id)?, o);
    let out_id = output_format(id, o);
    let px = img.width() as u64 * img.height() as u64;
    if px <= SAMPLE_PIXELS {
        encode(&img, &out_id, o, out)?;
        return file_len(out);
    }
    let f = (SAMPLE_PIXELS as f64 / px as f64).sqrt();
    let small = img.resize_exact(
        ((img.width() as f64 * f) as u32).max(1),
        ((img.height() as f64 * f) as u32).max(1),
        FilterType::Triangle,
    );
    encode(&small, &out_id, o, out)?;
    Ok((file_len(out)? as f64 * px as f64 / SAMPLE_PIXELS as f64) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{defaults, effective};

    fn noisy(w: u32, h: u32) -> DynamicImage {
        let mut s = 12345u32;
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(w, h, |x, y| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = (s >> 24) as u8 / 8;
            image::Rgb([(x as u8).wrapping_add(n), (y as u8).wrapping_add(n), (x as u8 ^ y as u8).wrapping_add(n)])
        }))
    }
    fn size(id: &str, level: u8, user: &Options) -> u64 {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("o.bin");
        let o = effective(id, level, user);
        encode(&noisy(200, 200), &output_format(id, &o), &o, &out).unwrap();
        file_len(&out).unwrap()
    }

    #[test]
    fn jpg_gets_smaller_with_level_and_options() {
        let none = Options::new();
        assert!(size("jpg", 100, &none) < size("jpg", 0, &none));
        // 4:2:0 is smaller than 4:4:4 at the same quality
        let q = |s: &str| Options::new().with("quality", "80").with("subsampling", s);
        assert!(size("jpg", 50, &q("420")) < size("jpg", 50, &q("444")));
    }

    #[test]
    fn png_modes() {
        let none = Options::new();
        assert!(size("png", 100, &none) < size("png", 0, &none));
        let few = Options::new().with("mode", "lossy").with("colors", "4");
        let many = Options::new().with("mode", "lossy").with("colors", "200");
        assert!(size("png", 0, &few) < size("png", 0, &many));
    }

    #[test]
    fn webp_lossless_and_quality() {
        let lossless = Options::new().with("lossless", "true");
        assert!(size("webp", 100, &Options::new()) < size("webp", 0, &lossless));
    }

    #[test]
    fn convert_to_and_resize() {
        let o = effective("jpg", 50, &Options::new().with("convert-to", "webp"));
        assert_eq!(output_format("jpg", &o), "webp");
        assert_eq!(output_format("png", &o), "png");
        let img = fit(noisy(200, 100), &Options::new().with("max-width", "100"));
        assert_eq!((img.width(), img.height()), (100, 50));
        let img = fit(noisy(200, 100), &Options::new().with("max-width", "500"));
        assert_eq!(img.width(), 200);
        let img = fit(noisy(200, 100), &Options::new().with("max-height", "25").with("max-width", "150"));
        assert_eq!((img.width(), img.height()), (50, 25));
        assert!(describe("jpg", &defaults("jpg", 50, &Options::new())).starts_with("Quality"));
    }
}
