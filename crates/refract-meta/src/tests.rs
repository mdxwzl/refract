use super::*;
use std::path::PathBuf;

fn jpeg(dir: &Path) -> PathBuf {
    let p = dir.join("photo.jpg");
    image::RgbImage::from_pixel(16, 16, image::Rgb([200, 100, 50])).save(&p).unwrap();
    p
}

fn wav(dir: &Path) -> PathBuf {
    let p = dir.join("tone.wav");
    let data = vec![0u8; 8000];
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&8000u32.to_le_bytes());
    b.extend_from_slice(&8000u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&8u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(data.len() as u32).to_le_bytes());
    b.extend_from_slice(&data);
    std::fs::write(&p, b).unwrap();
    p
}

fn pdf(dir: &Path) -> PathBuf {
    use lopdf::{Document, Object, Stream, dictionary};
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let content_id = doc.add_object(Stream::new(dictionary! {}, b"BT ET".to_vec()));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 200.into(), 200.into()], "Contents" => content_id,
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1 }),
    );
    let xmp = doc.add_object(Stream::new(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, b"<x/>".to_vec()));
    let cat = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id, "Metadata" => xmp });
    doc.trailer.set("Root", cat);
    let info = doc
        .add_object(dictionary! { "Title" => Object::string_literal("Old"), "Author" => Object::string_literal("Me") });
    doc.trailer.set("Info", info);
    let p = dir.join("doc.pdf");
    doc.save(&p).unwrap();
    p
}

fn ffmpeg_available() -> bool {
    refract_core::tools::find("ffmpeg").is_some() && refract_core::tools::find("ffprobe").is_some()
}

#[test]
fn file_times_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let p = jpeg(dir.path());
    let mut c = Changes::new();
    c.set("modified", "2020-01-02 03:04:05").set("accessed", "2020-01-03 03:04:05");
    if fstime::CAN_SET_CREATED {
        c.set("created", "2019-06-07 08:09:10");
    } else {
        assert!(write(&p, Changes::new().set("created", "2019-06-07")).is_err());
    }
    write(&p, &c).unwrap();
    let m = read(&p).unwrap();
    assert_eq!(m.value("modified"), Some("2020-01-02 03:04:05"));
    if fstime::CAN_SET_CREATED {
        assert_eq!(m.value("created"), Some("2019-06-07 08:09:10"));
    }
}

#[test]
fn older_modified_time_keeps_the_creation_time() {
    let dir = tempfile::tempdir().unwrap();
    let p = jpeg(dir.path());
    let before = read(&p).unwrap().value("created").map(str::to_string);
    write(&p, Changes::new().set("modified", "2001-02-03 04:05:06")).unwrap();
    let m = read(&p).unwrap();
    assert_eq!(m.value("modified"), Some("2001-02-03 04:05:06"));
    if fstime::CAN_SET_CREATED {
        assert_eq!(m.value("created").map(str::to_string), before);
    }
}

#[test]
fn photo_exif_roundtrip_and_strip() {
    let dir = tempfile::tempdir().unwrap();
    let p = jpeg(dir.path());
    let before = read(&p).unwrap();
    assert_eq!(before.kind, "photo");
    assert_eq!(before.value("date-taken"), None);

    let mut c = Changes::new();
    c.set("date-taken", "2023-07-08 09:10:11")
        .set("make", "Refract")
        .set("model", "Cam 1")
        .set("gps", "48.137154,-11.575382")
        .set("orientation", "6")
        .set("artist", "Me");
    write(&p, &c).unwrap();
    let m = read(&p).unwrap();
    assert_eq!(m.value("date-taken"), Some("2023-07-08 09:10:11"));
    assert_eq!(m.value("make"), Some("Refract"));
    assert_eq!(m.value("orientation"), Some("6"));
    let gps = m.value("gps").unwrap();
    let (lat, lon) = gps.split_once(',').unwrap();
    assert!((lat.parse::<f64>().unwrap() - 48.137154).abs() < 1e-4, "{gps}");
    assert!((lon.parse::<f64>().unwrap() + 11.575382).abs() < 1e-4, "{gps}");
    // the image is still a valid JPEG
    assert!(image::open(&p).is_ok());

    // only the location
    let r = strip(&p, &StripOptions { gps_only: true, ..Default::default() }).unwrap();
    assert_eq!(r.removed, ["GPS"]);
    let m = read(&p).unwrap();
    assert_eq!(m.value("gps"), None);
    assert_eq!(m.value("date-taken"), Some("2023-07-08 09:10:11"));
    assert!(strip(&p, &StripOptions { gps_only: true, ..Default::default() }).unwrap().is_empty());

    // everything, keeping the orientation
    let r = strip(&p, &StripOptions::default()).unwrap();
    assert!(r.removed.contains(&"EXIF".to_string()));
    let m = read(&p).unwrap();
    assert_eq!(m.value("date-taken"), None);
    assert_eq!(m.value("make"), None);
    assert_eq!(m.value("orientation"), Some("6"));
    assert!(image::open(&p).is_ok());

    // everything, no orientation
    strip(&p, &StripOptions { keep_orientation: false, ..Default::default() }).unwrap();
    assert_eq!(read(&p).unwrap().value("orientation"), None);
}

#[test]
fn photo_png_strip() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.png");
    image::RgbImage::from_pixel(8, 8, image::Rgb([1, 2, 3])).save(&p).unwrap();
    write(&p, Changes::new().set("date-taken", "2022-02-02 02:02:02").set("gps", "10.5,20.25")).unwrap();
    write(&p, Changes::new().set("make", "Cam")).unwrap();
    let m = read(&p).unwrap();
    assert_eq!(m.value("date-taken"), Some("2022-02-02 02:02:02"));
    assert_eq!(m.value("make"), Some("Cam"));
    assert!(m.value("gps").is_some());
    strip(&p, &StripOptions { gps_only: true, ..Default::default() }).unwrap();
    let m = read(&p).unwrap();
    assert_eq!((m.value("gps"), m.value("make")), (None, Some("Cam")));
    let r = strip(&p, &StripOptions::default()).unwrap();
    assert!(!r.is_empty());
    assert_eq!(read(&p).unwrap().value("date-taken"), None);
    assert!(image::open(&p).is_ok());
}

#[test]
fn keeps_file_times_when_editing_inside() {
    let dir = tempfile::tempdir().unwrap();
    let p = jpeg(dir.path());
    write(&p, Changes::new().set("modified", "2015-05-05 05:05:05")).unwrap();
    write(&p, Changes::new().set("make", "X")).unwrap();
    assert_eq!(read(&p).unwrap().value("modified"), Some("2015-05-05 05:05:05"));
    strip(&p, &StripOptions::default()).unwrap();
    assert_eq!(read(&p).unwrap().value("modified"), Some("2015-05-05 05:05:05"));
}

#[test]
fn all_dates() {
    let dir = tempfile::tempdir().unwrap();
    let p = jpeg(dir.path());
    write(&p, Changes::new().set_all_dates("2001-02-03 04:05:06")).unwrap();
    let m = read(&p).unwrap();
    assert_eq!(m.value("date-taken"), Some("2001-02-03 04:05:06"));
    assert_eq!(m.value("date-digitized"), Some("2001-02-03 04:05:06"));
    assert_eq!(m.value("modified"), Some("2001-02-03 04:05:06"));
    if fstime::CAN_SET_CREATED {
        assert_eq!(m.value("created"), Some("2001-02-03 04:05:06"));
    }
}

#[test]
fn unknown_key_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let p = jpeg(dir.path());
    assert!(write(&p, Changes::new().set("album", "x")).is_err());
    assert!(write(&p, Changes::new().set("date-taken", "nonsense")).is_err());
}

#[test]
fn wav_tag_roundtrip_and_strip() {
    let dir = tempfile::tempdir().unwrap();
    let p = wav(dir.path());
    let mut c = Changes::new();
    c.set("title", "Song").set("artist", "Band").set("album", "Record").set("date", "1999").set("genre", "Rock");
    write(&p, &c).unwrap();
    let m = read(&p).unwrap();
    assert_eq!(m.kind, "audio");
    assert_eq!(m.value("title"), Some("Song"));
    assert_eq!(m.value("artist"), Some("Band"));
    assert_eq!(m.value("album"), Some("Record"));
    assert_eq!(m.value("date"), Some("1999"));
    write(&p, Changes::new().remove("genre")).unwrap();
    assert_eq!(read(&p).unwrap().value("genre"), None);
    let r = strip(&p, &StripOptions::default()).unwrap();
    assert!(!r.is_empty());
    assert_eq!(read(&p).unwrap().value("title"), None);
}

#[test]
fn flac_and_mp3_tags_with_ffmpeg() {
    if !ffmpeg_available() {
        eprintln!("ffmpeg not found: skipping");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    for ext in ["flac", "mp3", "m4a", "ogg"] {
        let out = dir.path().join(format!("a.{ext}"));
        let mut cmd = refract_core::tools::command(&refract_core::tools::find("ffmpeg").unwrap());
        cmd.args(["-v", "error", "-f", "lavfi", "-i", "sine=duration=1"]).arg(&out);
        if refract_core::tools::run("ffmpeg", cmd, &refract_core::CancelToken::new()).is_err() {
            eprintln!("ffmpeg cannot encode {ext}: skipping");
            continue;
        }
        write(&out, Changes::new().set("title", "T").set("artist", "A").set("track", "3").set("date", "2020")).unwrap();
        let m = read(&out).unwrap();
        assert_eq!(m.value("title"), Some("T"), "{ext}");
        assert_eq!(m.value("artist"), Some("A"), "{ext}");
        assert_eq!(m.value("track"), Some("3"), "{ext}");
        assert!(m.value("date").is_some_and(|d| d.starts_with("2020")), "{ext}");
        strip(&out, &StripOptions::default()).unwrap();
        assert_eq!(read(&out).unwrap().value("title"), None, "{ext}");
    }
}

#[test]
fn pdf_info_roundtrip_and_strip() {
    let dir = tempfile::tempdir().unwrap();
    let p = pdf(dir.path());
    let m = read(&p).unwrap();
    assert_eq!(m.kind, "document");
    assert_eq!(m.value("title"), Some("Old"));
    let mut c = Changes::new();
    c.set("title", "Neu \u{fc}ber")
        .set("author", "Ich")
        .set("creation-date", "2010-10-10 10:10:10")
        .set("keywords", "a, b");
    write(&p, &c).unwrap();
    let m = read(&p).unwrap();
    assert_eq!(m.value("title"), Some("Neu \u{fc}ber"));
    assert_eq!(m.value("creation-date"), Some("2010-10-10 10:10:10"));
    assert_eq!(m.value("keywords"), Some("a, b"));
    let r = strip(&p, &StripOptions::default()).unwrap();
    assert_eq!(r.removed, ["document info", "XMP"]);
    let m = read(&p).unwrap();
    assert_eq!(m.value("title"), None);
    assert_eq!(m.value("author"), None);
    assert!(lopdf::Document::load(&p).is_ok());
}

#[test]
fn video_metadata_with_ffmpeg() {
    if !ffmpeg_available() {
        eprintln!("ffmpeg not found: skipping");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("clip.mp4");
    let mut cmd = refract_core::tools::command(&refract_core::tools::find("ffmpeg").unwrap());
    cmd.args(["-v", "error", "-f", "lavfi", "-i", "testsrc=duration=1:size=64x64:rate=10", "-pix_fmt", "yuv420p"])
        .arg(&p);
    refract_core::tools::run("ffmpeg", cmd, &refract_core::CancelToken::new()).unwrap();
    let mut c = Changes::new();
    c.set("title", "My clip")
        .set("creation-time", "2022-03-04 05:06:07")
        .set("comment", "hi")
        .set("modified", "2020-01-01");
    write(&p, &c).unwrap();
    let m = read(&p).unwrap();
    assert_eq!(m.value("title"), Some("My clip"));
    assert_eq!(m.value("creation-time"), Some("2022-03-04 05:06:07"));
    assert_eq!(m.value("comment"), Some("hi"));
    assert_eq!(m.value("modified"), Some("2020-01-01 00:00:00"));
    let r = strip(&p, &StripOptions::default()).unwrap();
    assert!(!r.is_empty());
    let m = read(&p).unwrap();
    assert_eq!(m.value("title"), None);
    assert_eq!(m.value("creation-time"), None);
}
