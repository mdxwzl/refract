//! Raster image reading and writing shared by the image, SVG and PDF backends.

use crate::util::{self, guard};
use image::codecs::{
    bmp::BmpEncoder,
    farbfeld::FarbfeldEncoder,
    gif::GifEncoder,
    hdr::HdrEncoder,
    ico::{IcoEncoder, IcoFrame},
    jpeg::JpegEncoder,
    openexr::OpenExrEncoder,
    png::PngEncoder,
    pnm::{PnmEncoder, PnmSubtype, SampleEncoding},
    qoi::QoiEncoder,
    tga::TgaEncoder,
    tiff::TiffEncoder,
};
use image::imageops::FilterType;
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, Rgb, RgbImage};
use refract_core::{Error, Options, Result};
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;

/// Camera RAW format ids.
pub const RAW_FORMATS: &[&str] = &["dng", "cr2", "cr3", "crw", "nef", "arw", "orf", "rw2", "raf", "pef", "srw"];

/// Formats decoded by the `image` crate directly.
const IMAGE_CRATE_READ: &[&str] = &[
    "png", "jpg", "gif", "webp", "bmp", "ico", "tiff", "tga", "ppm", "pgm", "pbm", "pam", "pnm", "qoi", "hdr", "exr",
    "dds", "ff",
];

/// Every raster format we can read.
pub fn read_formats() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = IMAGE_CRATE_READ.to_vec();
    v.extend(["heic", "jxl", "psd", "icns"]);
    v.extend(RAW_FORMATS);
    v
}

/// Every raster format we can write.
pub const WRITE_FORMATS: &[&str] = &[
    "png", "jpg", "gif", "webp", "avif", "bmp", "ico", "icns", "tiff", "tga", "ppm", "pgm", "pbm", "pam", "pnm", "qoi",
    "hdr", "exr", "ff",
];

fn dbg_err(e: impl std::fmt::Debug) -> Error {
    Error::Other(format!("{e:?}"))
}

fn image_format(id: &str) -> Option<ImageFormat> {
    Some(match id {
        "png" => ImageFormat::Png,
        "jpg" => ImageFormat::Jpeg,
        "gif" => ImageFormat::Gif,
        "webp" => ImageFormat::WebP,
        "bmp" => ImageFormat::Bmp,
        "ico" => ImageFormat::Ico,
        "tiff" => ImageFormat::Tiff,
        "tga" => ImageFormat::Tga,
        "ppm" | "pgm" | "pbm" | "pam" | "pnm" => ImageFormat::Pnm,
        "qoi" => ImageFormat::Qoi,
        "hdr" => ImageFormat::Hdr,
        "exr" => ImageFormat::OpenExr,
        "dds" => ImageFormat::Dds,
        "ff" => ImageFormat::Farbfeld,
        _ => return None,
    })
}

/// Decode `path` (of format `id`) into a [`DynamicImage`]. EXIF orientation is applied.
pub fn load(path: &Path, id: &str) -> Result<DynamicImage> {
    match id {
        "heic" => guard("HEIC decoder", || load_heic(path)),
        "jxl" => guard("JPEG XL decoder", || load_jxl(path)),
        "psd" => guard("PSD decoder", || load_psd(path)),
        "icns" => load_icns(path),
        i if RAW_FORMATS.contains(&i) => guard("RAW decoder", || load_raw(path)),
        other => {
            let fmt = image_format(other).ok_or_else(|| Error::Unsupported(format!("cannot read {other} images")))?;
            guard("image decoder", || {
                let reader = ImageReader::with_format(BufReader::new(File::open(path)?), fmt);
                let mut dec = reader.into_decoder().map_err(Error::other)?;
                let orientation = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
                let mut img = DynamicImage::from_decoder(dec).map_err(Error::other)?;
                img.apply_orientation(orientation);
                Ok(img)
            })
        }
    }
}

fn load_heic(path: &Path) -> Result<DynamicImage> {
    let data = std::fs::read(path)?;
    let out = heic::DecoderConfig::new().decode(&data, heic::PixelLayout::Rgba8).map_err(dbg_err)?;
    image::RgbaImage::from_raw(out.width, out.height, out.data)
        .map(DynamicImage::ImageRgba8)
        .ok_or_else(|| Error::other("HEIC decoder returned a malformed buffer"))
}

fn load_jxl(path: &Path) -> Result<DynamicImage> {
    let dec = jxl_oxide::integration::JxlDecoder::new(BufReader::new(File::open(path)?)).map_err(Error::other)?;
    DynamicImage::from_decoder(dec).map_err(Error::other)
}

fn load_psd(path: &Path) -> Result<DynamicImage> {
    let data = std::fs::read(path)?;
    let psd = psd::Psd::from_bytes(&data).map_err(dbg_err)?;
    image::RgbaImage::from_raw(psd.width(), psd.height(), psd.rgba())
        .map(DynamicImage::ImageRgba8)
        .ok_or_else(|| Error::other("PSD composite has an unexpected size"))
}

fn load_icns(path: &Path) -> Result<DynamicImage> {
    let fam = icns::IconFamily::read(BufReader::new(File::open(path)?)).map_err(Error::other)?;
    let best = fam
        .available_icons()
        .into_iter()
        .filter(|t| !t.is_mask())
        .max_by_key(|t| t.pixel_width() * t.pixel_height())
        .ok_or_else(|| Error::other("icon file contains no images"))?;
    let img = fam.get_icon_with_type(best).map_err(Error::other)?.convert_to(icns::PixelFormat::RGBA);
    image::RgbaImage::from_raw(img.width(), img.height(), img.data().to_vec())
        .map(DynamicImage::ImageRgba8)
        .ok_or_else(|| Error::other("icon has an unexpected size"))
}

fn load_raw(path: &Path) -> Result<DynamicImage> {
    rawler::analyze::raw_to_srgb(path, &rawler::decoders::RawDecodeParams::default()).map_err(Error::other)
}

/// Composite onto a solid background (or just drop alpha when `bg` is `None`).
pub fn flatten(img: &DynamicImage, bg: Option<[u8; 3]>) -> RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    let Some(bg) = bg else { return img.to_rgb8() };
    let mut out = RgbImage::new(rgba.width(), rgba.height());
    for (o, p) in out.pixels_mut().zip(rgba.pixels()) {
        let a = p[3] as u32;
        let mix = |c: u8, b: u8| ((c as u32 * a + b as u32 * (255 - a) + 127) / 255) as u8;
        *o = Rgb([mix(p[0], bg[0]), mix(p[1], bg[1]), mix(p[2], bg[2])]);
    }
    out
}

fn is_float(img: &DynamicImage) -> bool {
    matches!(img, DynamicImage::ImageRgb32F(_) | DynamicImage::ImageRgba32F(_))
}

fn is_16(img: &DynamicImage) -> bool {
    matches!(
        img,
        DynamicImage::ImageLuma16(_)
            | DynamicImage::ImageLumaA16(_)
            | DynamicImage::ImageRgb16(_)
            | DynamicImage::ImageRgba16(_)
    )
}

/// Resize according to the `width` / `height` options.
pub fn resize(img: DynamicImage, opts: &Options) -> DynamicImage {
    match util::target_size(img.width(), img.height(), opts) {
        Some((w, h)) => img.resize_exact(w, h, FilterType::Lanczos3),
        None => img,
    }
}

/// Encode `img` as format `to` into `out`. Applies the `width`/`height` options.
pub fn save(img: DynamicImage, to: &str, out: &Path, opts: &Options) -> Result<()> {
    let img = resize(img, opts);
    let quality = opts.i64_or("quality", 85).clamp(1, 100) as u8;
    let bg = util::background(opts);
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return Err(Error::other("image has no pixels"));
    }

    match to {
        "avif" => return save_avif(&img, out, opts),
        "webp" => return save_webp(&img, out, opts),
        "ico" => return save_ico(&img, out, opts),
        "icns" => return save_icns(&img, out),
        _ => {}
    }

    let mut f = BufWriter::new(File::create(out)?);
    let res: image::ImageResult<()> = match to {
        "jpg" => {
            if img.color().has_color() {
                let rgb = flatten(&img, bg);
                JpegEncoder::new_with_quality(&mut f, quality).write_image(rgb.as_raw(), w, h, ExtendedColorType::Rgb8)
            } else {
                let l = DynamicImage::ImageRgb8(flatten(&img, bg)).to_luma8();
                JpegEncoder::new_with_quality(&mut f, quality).write_image(l.as_raw(), w, h, ExtendedColorType::L8)
            }
        }
        "png" => {
            let img = if is_float(&img) { DynamicImage::ImageRgba16(img.to_rgba16()) } else { img };
            img.write_with_encoder(PngEncoder::new(&mut f))
        }
        "gif" => DynamicImage::ImageRgba8(img.to_rgba8()).write_with_encoder(GifEncoder::new_with_speed(&mut f, 10)),
        "bmp" => DynamicImage::ImageRgb8(flatten(&img, bg)).write_with_encoder(BmpEncoder::new(&mut f)),
        "tiff" => {
            let img = if is_float(&img) {
                DynamicImage::ImageRgba16(img.to_rgba16())
            } else if is_16(&img) || matches!(img, DynamicImage::ImageLuma8(_) | DynamicImage::ImageRgb8(_)) {
                img
            } else {
                DynamicImage::ImageRgba8(img.to_rgba8())
            };
            let img = if matches!(img, DynamicImage::ImageLumaA16(_)) {
                DynamicImage::ImageRgba16(img.to_rgba16())
            } else {
                img
            };
            img.write_with_encoder(TiffEncoder::new(&mut f))
        }
        "tga" => DynamicImage::ImageRgba8(img.to_rgba8()).write_with_encoder(TgaEncoder::new(&mut f)),
        "ppm" | "pnm" => DynamicImage::ImageRgb8(flatten(&img, bg))
            .write_with_encoder(PnmEncoder::new(&mut f).with_subtype(PnmSubtype::Pixmap(SampleEncoding::Binary))),
        "pgm" => DynamicImage::ImageLuma8(DynamicImage::ImageRgb8(flatten(&img, bg)).to_luma8())
            .write_with_encoder(PnmEncoder::new(&mut f).with_subtype(PnmSubtype::Graymap(SampleEncoding::Binary))),
        "pbm" => {
            // Packed P4 bitmap, 1 = black.
            let l = DynamicImage::ImageRgb8(flatten(&img, bg)).to_luma8();
            let row = (w as usize).div_ceil(8);
            let mut data = format!("P4\n{w} {h}\n").into_bytes();
            for y in 0..h {
                let mut bytes = vec![0u8; row];
                for x in 0..w {
                    if l.get_pixel(x, y).0[0] < 128 {
                        bytes[(x / 8) as usize] |= 0x80 >> (x % 8);
                    }
                }
                data.extend_from_slice(&bytes);
            }
            f.write_all(&data).map_err(image::ImageError::IoError)
        }
        "pam" => DynamicImage::ImageRgba8(img.to_rgba8())
            .write_with_encoder(PnmEncoder::new(&mut f).with_subtype(PnmSubtype::ArbitraryMap)),
        "qoi" => DynamicImage::ImageRgba8(img.to_rgba8()).write_with_encoder(QoiEncoder::new(&mut f)),
        "hdr" => {
            let rgb = img.to_rgb32f();
            let px: Vec<Rgb<f32>> = rgb.pixels().copied().collect();
            HdrEncoder::new(&mut f).encode(&px, w as usize, h as usize)
        }
        "exr" => DynamicImage::ImageRgba32F(img.to_rgba32f()).write_with_encoder(OpenExrEncoder::new(&mut f)),
        "ff" => DynamicImage::ImageRgba16(img.to_rgba16()).write_with_encoder(FarbfeldEncoder::new(&mut f)),
        other => return Err(Error::Unsupported(format!("cannot write {other} images"))),
    };
    res.map_err(Error::other)?;
    f.flush()?;
    Ok(())
}

fn save_webp(img: &DynamicImage, out: &Path, opts: &Options) -> Result<()> {
    let (w, h) = (img.width(), img.height());
    if w > 16383 || h > 16383 {
        return Err(Error::other("WebP supports at most 16383 pixels per side"));
    }
    let rgba = img.to_rgba8();
    let mut cfg = webp::WebPConfig::new().map_err(|_| Error::other("could not initialise the WebP encoder"))?;
    cfg.lossless = opts.bool_or("lossless", false) as i32;
    cfg.quality = opts.i64_or("quality", 85).clamp(1, 100) as f32;
    cfg.method = 4;
    cfg.thread_level = 1;
    let enc = webp::Encoder::from_rgba(rgba.as_raw(), w, h);
    let mem = enc.encode_advanced(&cfg).map_err(|e| Error::Other(format!("WebP encoding failed: {e:?}")))?;
    std::fs::write(out, &*mem)?;
    Ok(())
}

fn save_avif(img: &DynamicImage, out: &Path, opts: &Options) -> Result<()> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let rgba = img.to_rgba8();
    let px: Vec<rgb::RGBA8> = rgba.pixels().map(|p| rgb::RGBA8::new(p[0], p[1], p[2], p[3])).collect();
    let quality = opts.i64_or("quality", 80).clamp(1, 100) as f32;
    let speed = opts.i64_or("speed", 6).clamp(1, 10) as u8;
    let enc = ravif::Encoder::new().with_quality(quality).with_alpha_quality(quality).with_speed(speed);
    let res = enc.encode_rgba(ravif::Img::new(&px[..], w, h)).map_err(Error::other)?;
    std::fs::write(out, res.avif_file)?;
    Ok(())
}

/// Fit `img` into a transparent `size`x`size` square.
fn square(img: &DynamicImage, size: u32) -> image::RgbaImage {
    let scaled = img.resize(size, size, FilterType::Lanczos3).to_rgba8();
    let mut canvas = image::RgbaImage::new(size, size);
    let (x, y) = ((size - scaled.width()) / 2, (size - scaled.height()) / 2);
    image::imageops::overlay(&mut canvas, &scaled, x as i64, y as i64);
    canvas
}

fn icon_sizes(img: &DynamicImage, candidates: &[u32]) -> Vec<u32> {
    let max = img.width().max(img.height());
    let mut v: Vec<u32> = candidates.iter().copied().filter(|s| *s <= max).collect();
    if v.is_empty() {
        v.push(candidates[0]);
    }
    v
}

fn save_ico(img: &DynamicImage, out: &Path, opts: &Options) -> Result<()> {
    // An explicit width/height (already applied by `resize`) gives a single-image icon.
    let sizes = if opts.i64("width").is_some() || opts.i64("height").is_some() {
        vec![img.width().max(img.height()).clamp(1, 256)]
    } else {
        icon_sizes(img, &[16, 32, 48, 64, 128, 256])
    };
    let bufs: Vec<(u32, image::RgbaImage)> = sizes.iter().map(|s| (*s, square(img, *s))).collect();
    let frames = bufs
        .iter()
        .map(|(s, b)| IcoFrame::as_png(b.as_raw(), *s, *s, ExtendedColorType::Rgba8))
        .collect::<image::ImageResult<Vec<_>>>()
        .map_err(Error::other)?;
    let f = BufWriter::new(File::create(out)?);
    IcoEncoder::new(f).encode_images(&frames).map_err(Error::other)
}

fn save_icns(img: &DynamicImage, out: &Path) -> Result<()> {
    let sizes = icon_sizes(img, &[16, 32, 64, 128, 256, 512]);
    let mut fam = icns::IconFamily::new();
    for s in sizes {
        let b = square(img, s);
        let icon = icns::Image::from_data(icns::PixelFormat::RGBA, s, s, b.into_raw()).map_err(Error::other)?;
        fam.add_icon(&icon).map_err(Error::other)?;
    }
    fam.write(BufWriter::new(File::create(out)?)).map_err(Error::other)
}
