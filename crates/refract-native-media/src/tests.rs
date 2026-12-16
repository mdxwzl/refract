use crate::{backends, imgio, pdf};
use image::{DynamicImage, Rgba, RgbaImage};
use refract_core::{ConvertRequest, Engine, Options, format};
use std::path::{Path, PathBuf};

fn engine() -> Engine {
    Engine::new(backends())
}

fn gradient(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| Rgba([(x * 255 / w) as u8, (y * 255 / h) as u8, 128, 255]))
}

fn run(e: &Engine, input: &Path, to: &'static str, out: &Path, opts: Options) -> refract_core::Result<Vec<PathBuf>> {
    let req = ConvertRequest {
        input: input.to_path_buf(),
        output: out.to_path_buf(),
        from: None,
        to,
        options: opts,
        overwrite: true,
    };
    e.convert(&req, &|_| {}, &refract_core::CancelToken::new()).map(|r| r.outputs)
}

fn run_from(
    e: &Engine,
    input: &Path,
    from: &'static str,
    to: &'static str,
    out: &Path,
    opts: Options,
) -> refract_core::Result<Vec<PathBuf>> {
    let req = ConvertRequest {
        input: input.to_path_buf(),
        output: out.to_path_buf(),
        from: Some(from),
        to,
        options: opts,
        overwrite: true,
    };
    e.convert(&req, &|_| {}, &refract_core::CancelToken::new()).map(|r| r.outputs)
}

#[test]
fn every_edge_uses_known_formats() {
    let mut total = 0;
    for b in backends() {
        let edges = b.edges();
        total += edges.len();
        for e in edges {
            for id in [e.from, e.to] {
                let f = format::get(id).unwrap_or_else(|| panic!("{}: unknown format id '{id}'", b.id()));
                assert_eq!(f.id, id, "{}: '{id}' is not the canonical id", b.id());
            }
        }
    }
    assert!(total > 400, "expected many edges, got {total}");
}

#[test]
fn backend_ids_are_unique() {
    let mut ids: Vec<_> = backends().iter().map(|b| b.id()).collect();
    ids.sort();
    let n = ids.len();
    ids.dedup();
    assert_eq!(n, ids.len());
}

#[test]
fn png_to_every_writable_format_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("in.png");
    gradient(48, 32).save(&src).unwrap();
    let e = engine();
    for to in imgio::WRITE_FORMATS {
        if *to == "png" {
            continue;
        }
        let out = dir.path().join(format!("out.{to}"));
        run_from(&e, &src, "png", to, &out, Options::new()).unwrap_or_else(|err| panic!("png → {to}: {err}"));
        assert!(std::fs::metadata(&out).unwrap().len() > 0, "{to} empty");
        // Read back with our own loader where we support the format.
        if imgio::read_formats().contains(to) {
            let back = imgio::load(&out, to).unwrap_or_else(|err| panic!("reading back {to}: {err}"));
            assert!(back.width() >= 16 && back.height() >= 16, "{to}: {}x{}", back.width(), back.height());
            if !matches!(*to, "ico" | "icns") {
                assert_eq!((back.width(), back.height()), (48, 32), "{to} size");
            }
        }
    }
}

#[test]
fn all_readable_image_formats_convert_to_png() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("in.png");
    gradient(40, 40).save(&src).unwrap();
    let e = engine();
    for from in imgio::WRITE_FORMATS {
        if *from == "png" || !imgio::read_formats().contains(from) || *from == "avif" {
            continue;
        }
        let mid = dir.path().join(format!("mid.{from}"));
        run_from(&e, &src, "png", from, &mid, Options::new()).unwrap();
        let out = dir.path().join(format!("back-{from}.png"));
        run_from(&e, &mid, from, "png", &out, Options::new()).unwrap_or_else(|err| panic!("{from} → png: {err}"));
        image::open(&out).unwrap_or_else(|err| panic!("{from} → png output unreadable: {err}"));
    }
}

#[test]
fn resize_and_quality_options() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("in.png");
    gradient(100, 50).save(&src).unwrap();
    let e = engine();
    let out = dir.path().join("small.jpg");
    run(&e, &src, "jpg", &out, Options::new().with("width", "40").with("quality", "50")).unwrap();
    let img = image::open(&out).unwrap();
    assert_eq!((img.width(), img.height()), (40, 20));
    let out = dir.path().join("h.webp");
    run(&e, &src, "webp", &out, Options::new().with("height", "10").with("lossless", "true")).unwrap();
    let img = image::open(&out).unwrap();
    assert_eq!((img.width(), img.height()), (20, 10));
}

#[test]
fn alpha_flattened_with_background() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("t.png");
    RgbaImage::from_pixel(8, 8, Rgba([255, 0, 0, 0])).save(&src).unwrap();
    let e = engine();
    let out = dir.path().join("t.bmp");
    run(&e, &src, "bmp", &out, Options::new().with("background", "#00ff00")).unwrap();
    let px = image::open(&out).unwrap().to_rgb8().get_pixel(0, 0).0;
    assert_eq!(px, [0, 255, 0]);
}

#[test]
fn ico_is_multi_size() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("big.png");
    gradient(256, 256).save(&src).unwrap();
    let out = dir.path().join("a.ico");
    run(&engine(), &src, "ico", &out, Options::new()).unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), 6, "ico image count");
}

#[test]
fn corrupt_input_is_an_error_not_a_panic() {
    let dir = tempfile::tempdir().unwrap();
    let e = engine();
    for (ext, id) in
        [("png", "png"), ("heic", "heic"), ("jxl", "jxl"), ("psd", "psd"), ("cr2", "cr2"), ("icns", "icns")]
    {
        let src = dir.path().join(format!("bad.{ext}"));
        std::fs::write(&src, b"definitely not an image, just some bytes").unwrap();
        let out = dir.path().join(format!("bad-{ext}.jpg"));
        assert!(run_from(&e, &src, id, "jpg", &out, Options::new()).is_err(), "{ext}");
    }
}

const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32" viewBox="0 0 64 32">
<rect width="64" height="32" fill="#336699"/><circle cx="32" cy="16" r="10" fill="#ffcc00"/></svg>"##;

#[test]
fn svg_conversions() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("a.svg");
    std::fs::write(&src, SVG).unwrap();
    let e = engine();
    let png = dir.path().join("a.png");
    run(&e, &src, "png", &png, Options::new()).unwrap();
    let img = image::open(&png).unwrap();
    assert_eq!((img.width(), img.height()), (64, 32));
    let big = dir.path().join("big.png");
    run(&e, &src, "png", &big, Options::new().with("width", "256")).unwrap();
    assert_eq!(image::open(&big).unwrap().height(), 128);
    let jpg = dir.path().join("a.jpg");
    run(&e, &src, "jpg", &jpg, Options::new()).unwrap();
    image::open(&jpg).unwrap();
    let pdf = dir.path().join("a.pdf");
    run(&e, &src, "pdf", &pdf, Options::new()).unwrap();
    assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
    // svg → svgz → png
    let svgz = dir.path().join("a.svgz");
    run(&e, &src, "svgz", &svgz, Options::new()).unwrap();
    let png2 = dir.path().join("b.png");
    run_from(&e, &svgz, "svgz", "png", &png2, Options::new()).unwrap();
    assert_eq!(image::open(&png2).unwrap().width(), 64);
}

#[test]
fn images_to_pdf() {
    let dir = tempfile::tempdir().unwrap();
    let e = engine();
    // PNG with alpha → PDF
    let png = dir.path().join("a.png");
    gradient(30, 20).save(&png).unwrap();
    let out = dir.path().join("a.pdf");
    run(&e, &png, "pdf", &out, Options::new()).unwrap();
    let doc = lopdf::Document::load(&out).unwrap();
    assert_eq!(doc.get_pages().len(), 1);
    // JPEG is embedded untouched.
    let jpg = dir.path().join("a.jpg");
    DynamicImage::ImageRgba8(gradient(30, 20)).to_rgb8().save(&jpg).unwrap();
    let out2 = dir.path().join("b.pdf");
    run(&e, &jpg, "pdf", &out2, Options::new().with("dpi", "72")).unwrap();
    let bytes = std::fs::read(&out2).unwrap();
    let jpeg_bytes = std::fs::read(&jpg).unwrap();
    assert!(bytes.windows(jpeg_bytes.len()).any(|w| w == &jpeg_bytes[..]), "JPEG not embedded as-is");
    assert_eq!(lopdf::Document::load(&out2).unwrap().get_pages().len(), 1);
}

#[test]
fn pdf_text_extraction_without_pdfium() {
    use lopdf::{Document, Object, Stream, dictionary};
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
    let content = b"BT /F1 24 Tf 72 700 Td (Hello refract) Tj ET".to_vec();
    let content_id = doc.add_object(Stream::new(dictionary! {}, content));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Contents" => content_id,
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1 }),
    );
    let cat = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", cat);
    let dir = tempfile::tempdir().unwrap();
    let pdf_path = dir.path().join("t.pdf");
    doc.save(&pdf_path).unwrap();
    let out = dir.path().join("t.txt");
    let e = engine();
    run_from(&e, &pdf_path, "pdf", "txt", &out, Options::new().with("via", "native-pdf-text")).unwrap();
    assert!(std::fs::read_to_string(&out).unwrap().contains("Hello refract"));
}

#[test]
fn pdfium_pages_if_available() {
    let e = engine();
    let status = e.status().into_iter().find(|s| s.id == "native-pdf").unwrap();
    if !status.availability.is_ready() {
        eprintln!("pdfium not installed: skipping PDF → image test");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let svg = dir.path().join("a.svg");
    std::fs::write(&svg, SVG).unwrap();
    let pdf_path = dir.path().join("a.pdf");
    run(&e, &svg, "pdf", &pdf_path, Options::new()).unwrap();
    let out = dir.path().join("page.png");
    let outs = run_from(&e, &pdf_path, "pdf", "png", &out, Options::new().with("dpi", "96")).unwrap();
    assert_eq!(outs.len(), 1);
    image::open(&outs[0]).unwrap();
}

#[test]
fn page_ranges() {
    assert_eq!(pdf::parse_pages("1-3,5", 10).unwrap(), vec![0, 1, 2, 4]);
    assert_eq!(pdf::parse_pages("8-", 10).unwrap(), vec![7, 8, 9]);
    assert_eq!(pdf::parse_pages("2,2,1", 3).unwrap(), vec![0, 1]);
    assert!(pdf::parse_pages("0", 3).is_err());
    assert!(pdf::parse_pages("x", 3).is_err());
    assert!(pdf::parse_pages("9", 3).is_err());
}

fn write_sine(path: &Path, rate: u32, channels: u16, secs: f32) {
    let spec =
        hound::WavSpec { channels, sample_rate: rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..(rate as f32 * secs) as usize {
        let v = ((i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 12000.0) as i16;
        for _ in 0..channels {
            w.write_sample(v).unwrap();
        }
    }
    w.finalize().unwrap();
}

#[test]
fn audio_wav_flac_roundtrip_with_resample() {
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("a.wav");
    write_sine(&wav, 44100, 2, 0.5);
    let e = engine();
    let flac = dir.path().join("a.flac");
    run(&e, &wav, "flac", &flac, Options::new()).unwrap();
    assert!(std::fs::read(&flac).unwrap().starts_with(b"fLaC"));
    let out = dir.path().join("b.wav");
    run(
        &e,
        &flac,
        "wav",
        &out,
        Options::new().with("sample-rate", "22050").with("channels", "1").with("via", "native-audio"),
    )
    .unwrap();
    let r = hound::WavReader::open(&out).unwrap();
    assert_eq!(r.spec().sample_rate, 22050);
    assert_eq!(r.spec().channels, 1);
    let frames = r.duration();
    assert!((10_500..=11_600).contains(&frames), "frames = {frames}");
}
