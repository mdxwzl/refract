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

pub fn compress(input: &Path, output: &Path, id: &str, o: &Options, scratch: &Path) -> Result<Option<String>> {
    let img = fit(imgio::load(input, id)?, o);
    let out_id = output_format(id, o);
    let Some(target) = crate::target_bytes(o)? else {
        encode(&img, &out_id, o, output)?;
        return Ok(None);
    };
    let src_len = file_len(input)?;
    if src_len <= target {
        // Already small enough: compress with the current settings, keeping the original if that is smaller.
        encode(&img, &out_id, o, output)?;
        let untouched = o.i64_or("max-width", 0) == 0 && o.i64_or("max-height", 0) == 0 && out_id == id;
        if untouched && file_len(output)? >= src_len {
            std::fs::copy(input, output)?;
        }
        return Ok(None);
    }
    fit_to_size(&img, &out_id, o, target, output, scratch)
}

/// Lowest and highest quality tried when fitting to a size.
const Q_MIN: u8 = 5;
const Q_MAX: u8 = 95;
/// Quality used while downscaling.
const Q_SCALED: u8 = 40;
/// Downscale steps (percent) when even the lowest quality is too big.
pub(crate) const SCALE_STEPS: [u32; 8] = [90, 80, 70, 60, 50, 40, 30, 25];

/// Highest quality in `lo..=hi` for which `fits` is true, assuming size grows with quality (binary search,
/// at most `max_steps` calls).
pub(crate) fn bisect_quality(
    lo: u8,
    hi: u8,
    max_steps: u32,
    mut fits: impl FnMut(u8) -> Result<bool>,
) -> Result<Option<u8>> {
    let (mut lo, mut hi) = (lo as i32, hi as i32);
    let mut best = None;
    for _ in 0..max_steps {
        if lo > hi {
            break;
        }
        let mid = (lo + hi) / 2;
        if fits(mid as u8)? {
            best = Some(mid as u8);
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    Ok(best)
}

/// Next downscale step (percent) after an encode at `pct` produced `len` bytes for `target`: size roughly follows
/// the pixel count, so jump straight to the largest step predicted to fit (with a small margin).
pub(crate) fn next_scale(pct: u32, len: u64, target: u64) -> Option<u32> {
    let predicted = pct as f64 * (target as f64 / len.max(1) as f64).sqrt() * 0.97;
    let below = || SCALE_STEPS.iter().copied().filter(move |s| *s < pct);
    below().find(|s| *s as f64 <= predicted).or_else(|| below().next_back())
}

/// PNG ladder: (palette colors or `None` for lossless, scale percent), lightest first.
pub(crate) fn png_steps() -> Vec<(Option<u32>, u32)> {
    let mut v = vec![(None, 100)];
    v.extend([256, 128, 64, 32, 16].map(|c| (Some(c), 100)));
    v.extend(SCALE_STEPS.iter().map(|s| (Some(32), *s)));
    v
}

fn scaled(img: &DynamicImage, pct: u32) -> DynamicImage {
    if pct >= 100 {
        return img.clone();
    }
    img.resize_exact(
        ((img.width() as f64 * pct as f64 / 100.0).round() as u32).max(1),
        ((img.height() as f64 * pct as f64 / 100.0).round() as u32).max(1),
        FilterType::Lanczos3,
    )
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

/// Largest output that is at most `target` bytes: quality search first, then downscaling. When nothing fits the
/// smallest attempt is written and a note says so.
fn fit_to_size(
    img: &DynamicImage,
    out_id: &str,
    o: &Options,
    target: u64,
    output: &Path,
    scratch: &Path,
) -> Result<Option<String>> {
    let tmp = scratch.join("fit.tmp");
    let ok = scratch.join("fit.ok");
    let enc = |im: &DynamicImage, oo: &Options| -> Result<u64> {
        encode(im, out_id, oo, &tmp)?;
        file_len(&tmp)
    };
    let mut last_len;
    if out_id == "png" {
        last_len = u64::MAX;
        for (colors, pct) in png_steps() {
            let oo = match colors {
                None => o.merged(&Options::new().with("mode", "lossless")),
                Some(c) => o.merged(&Options::new().with("mode", "lossy").with("colors", c.to_string())),
            };
            last_len = enc(&scaled(img, pct), &oo)?;
            if last_len <= target {
                std::fs::copy(&tmp, output)?;
                return Ok(None);
            }
        }
    } else {
        let base = o.merged(&Options::new().with("lossless", "false"));
        let with_q = |q: u8| base.merged(&Options::new().with("quality", q.to_string()));
        let found = bisect_quality(Q_MIN, Q_MAX, 7, |q| {
            let len = enc(img, &with_q(q))?;
            let fits = len <= target;
            if fits {
                std::fs::copy(&tmp, &ok)?;
            }
            Ok(fits)
        })?;
        if found.is_some() {
            std::fs::copy(&ok, output)?;
            return Ok(None);
        }
        let mut pct = 90;
        loop {
            last_len = enc(&scaled(img, pct), &with_q(Q_SCALED))?;
            if last_len <= target {
                std::fs::copy(&tmp, output)?;
                return Ok(None);
            }
            match next_scale(pct, last_len, target) {
                Some(p) => pct = p,
                None => break,
            }
        }
    }
    std::fs::copy(&tmp, output)?;
    Ok(Some(format!("Could not get under {}; smallest was {}", mb(target), mb(last_len))))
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
    let opts = oxipng::Options::from_preset(o.i64_or("oxipng-level", 2).clamp(0, 6) as u8);
    if o.str("mode") == Some("lossy") {
        let colors = o.i64_or("colors", 256).clamp(2, 256) as u32;
        let dither = o.i64_or("dither", 100).clamp(0, 100) as f32 / 100.0;
        // handed over as palette and indices: writing full RGBA first would make oxipng search for the palette again
        let png = quantize(img, colors, dither)?.create_optimized_png(&opts).map_err(Error::other)?;
        std::fs::write(out, png)?;
        return Ok(());
    }
    let plain = out.with_extension("plain.png");
    imgio::save(img.clone(), "png", &plain, &Options::new())?;
    let bytes = std::fs::read(&plain)?;
    let _ = std::fs::remove_file(&plain);
    let smaller = oxipng::optimize_from_memory(&bytes, &opts).map_err(Error::other)?;
    std::fs::write(out, if smaller.len() < bytes.len() { smaller } else { bytes })?;
    Ok(())
}

/// Reduce to at most `colors` colors: an image with a palette.
fn quantize(img: &DynamicImage, colors: u32, dither: f32) -> Result<oxipng::RawImage> {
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
    oxipng::RawImage::new(w as u32, h as u32, oxipng::ColorType::Indexed { palette }, oxipng::BitDepth::Eight, indices)
        .map_err(Error::other)
}

/// Pixel budget for estimates; larger images are downscaled and the size scaled back up.
const SAMPLE_PIXELS: u64 = 3_000_000;

pub fn estimate(input: &Path, out: &Path, id: &str, o: &Options) -> Result<u64> {
    if let Some(target) = crate::target_bytes(o)? {
        // Fit-to-size lands at or just under the target, unless the best quality is already smaller.
        let best = o.merged(&Options::new().with("mode", "lossless").with("lossless", "false").with("quality", "95"));
        let e = estimate_plain(input, out, id, &best)?;
        return Ok(e.min(target).min(file_len(input)?.max(1)));
    }
    estimate_plain(input, out, id, o)
}

fn estimate_plain(input: &Path, out: &Path, id: &str, o: &Options) -> Result<u64> {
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
    #[test]
    fn quality_bisect_and_scale_steps() {
        // size grows with quality; fits when q <= 62
        let mut calls = 0;
        let q = bisect_quality(Q_MIN, Q_MAX, 7, |q| {
            calls += 1;
            Ok(q <= 62)
        })
        .unwrap();
        assert_eq!(q, Some(62));
        assert!(calls <= 7);
        assert_eq!(bisect_quality(5, 95, 7, |_| Ok(false)).unwrap(), None);
        assert_eq!(bisect_quality(5, 95, 7, |_| Ok(true)).unwrap(), Some(95));
        // 4x too big -> about half the side length
        assert_eq!(next_scale(90, 4_000_000, 1_000_000), Some(40));
        assert_eq!(next_scale(90, 1_000_100, 1_000_000), Some(80));
        assert_eq!(next_scale(25, 10, 1), None);
        assert_eq!(next_scale(30, 1_000_000_000, 1), Some(25));
        let steps = png_steps();
        assert_eq!(steps[0], (None, 100));
        assert!(steps.windows(2).all(|w| w[1].1 <= w[0].1));
        assert_eq!(steps.last(), Some(&(Some(32), 25)));
    }

    #[test]
    fn fits_a_target_size() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("in.jpg");
        let img = noisy(400, 400);
        encode(&img, "jpg", &effective("jpg", 0, &Options::new()), &src).unwrap();
        let big = file_len(&src).unwrap();
        let target = big / 3;
        let o = effective(
            "jpg",
            0,
            &Options::new().with("mode", "size").with("target-size", (target as f64 / 1e6).to_string()),
        );
        let out = dir.path().join("out.jpg");
        let note = compress(&src, &out, "jpg", &o, dir.path()).unwrap();
        assert!(note.is_none());
        let len = file_len(&out).unwrap();
        assert!(len <= target && len > target / 3, "{len} vs {target}");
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
