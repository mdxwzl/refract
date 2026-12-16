//! Real compressions with generated files. Needs ffmpeg (and gifsicle for the GIF lossy path).
//! Run: `cargo test -p refract-compress --test real -- --ignored --nocapture`

use refract_compress::{Params, compress, estimate};
use refract_core::{CancelToken, Ctx, tools};
use std::path::{Path, PathBuf};

fn ffmpeg(args: &[&str]) {
    let p = tools::find("ffmpeg").expect("ffmpeg not found");
    let out = std::process::Command::new(p).args(["-v", "error", "-y"]).args(args).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn real(dir: &Path, input: &Path, id: &str, level: u8, opts: &[(&str, &str)]) -> (u64, u64, u64) {
    let mut p = Params { level, ..Default::default() };
    for (k, v) in opts {
        p.opts.insert(k.to_string(), v.to_string());
    }
    let cancel = CancelToken::new();
    let est = estimate(input, id, &p, &cancel).unwrap().bytes;
    let out = dir.join(format!("out-{level}-{}.{id}", opts.len()));
    let scratch = dir.join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    let noop = |_f: f32| {};
    let ctx = Ctx::new(&noop, &cancel, &scratch);
    compress(input, &out, id, &p, &ctx).unwrap();
    let (orig, real) = (std::fs::metadata(input).unwrap().len(), std::fs::metadata(&out).unwrap().len());
    let err = (est as f64 - real as f64) / real as f64 * 100.0;
    println!(
        "{id:5} level {level:3} {opts:?}: original {orig} -> real {real} ({:+.0}%), estimate {est} ({err:+.0}% off)",
        (real as f64 / orig as f64 - 1.0) * 100.0
    );
    (orig, real, est)
}

#[test]
#[ignore]
fn compress_generated_files() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let gif: PathBuf = d.join("t.gif");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=480x360:rate=15",
        "-t",
        "3",
        "-vf",
        "noise=alls=12:allf=t",
        gif.to_str().unwrap(),
    ]);
    let mp4 = d.join("t.mp4");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=1280x720:rate=30:duration=5",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=5",
        "-c:v",
        "libx264",
        "-crf",
        "18",
        "-c:a",
        "aac",
        "-b:a",
        "192k",
        "-pix_fmt",
        "yuv420p",
        mp4.to_str().unwrap(),
    ]);
    let long = d.join("long.mp4");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=640x360:rate=25:duration=24",
        "-c:v",
        "libx264",
        "-crf",
        "20",
        "-pix_fmt",
        "yuv420p",
        long.to_str().unwrap(),
    ]);
    let wav = d.join("t.wav");
    ffmpeg(&["-f", "lavfi", "-i", "sine=frequency=440:duration=5", wav.to_str().unwrap()]);
    let jpg = d.join("t.jpg");
    let png = d.join("t.png");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=1280x720:rate=1:duration=1",
        "-frames:v",
        "1",
        "-q:v",
        "2",
        jpg.to_str().unwrap(),
    ]);
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=1:duration=1", "-frames:v", "1", png.to_str().unwrap()]);

    let mut worst: f64 = 0.0;
    let mut track = |r: (u64, u64, u64)| worst = worst.max(((r.2 as f64 - r.1 as f64) / r.1 as f64).abs());
    for l in [0u8, 50, 100] {
        track(real(d, &gif, "gif", l, &[]));
    }
    let lossy0 = real(d, &gif, "gif", 30, &[("lossy", "0")]);
    let lossy150 = real(d, &gif, "gif", 30, &[("lossy", "150")]);
    println!("gif lossy 0: {}  lossy 150: {}", lossy0.1, lossy150.1);
    assert!(lossy150.1 < lossy0.1);
    for l in [0u8, 50, 100] {
        track(real(d, &jpg, "jpg", l, &[]));
        track(real(d, &png, "png", l, &[]));
        track(real(d, &mp4, "mp4", l, &[]));
        track(real(d, &wav, "mp3", l, &[]));
    }
    track(real(d, &long, "mp4", 50, &[]));
    track(real(d, &long, "mp4", 80, &[]));
    track(real(d, &jpg, "jpg", 50, &[("convert-to", "webp")]));
    track(real(d, &mp4, "mp4", 50, &[("codec", "h265")]));
    track(real(d, &mp4, "mp4", 50, &[("mode", "size"), ("target-size", "0.3")]));
    println!("worst estimate error: {:.0}%", worst * 100.0);
}
