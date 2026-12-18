//! Level -> concrete settings (`defaults`), the option controls per type (`specs`) and small helpers.
//!
//! Every setting is a kebab-case string option. The slider level fills in all defaults; any key the
//! user sets explicitly (the Advanced controls) overrides just that one.

use refract_core::{OptionSpec, Options};

pub fn lerp(a: f64, b: f64, level: u8) -> f64 {
    a + (b - a) * (level.min(100) as f64 / 100.0)
}

/// JPEG / WebP / AVIF quality: 92 (light) down to 35 (strong).
pub fn image_quality(level: u8) -> u8 {
    lerp(92.0, 35.0, level).round() as u8
}

/// PNG palette size. `None` = lossless optimisation only (low levels).
pub fn png_colors(level: u8) -> Option<u32> {
    if level < 35 {
        return None;
    }
    let t = (level - 35) as f64 / 65.0;
    Some((256.0 * (32.0f64 / 256.0).powf(t)).round() as u32)
}

/// Audio bitrate (kbps) for a level, snapped to a common value.
pub fn audio_bitrate(level: u8) -> u32 {
    let v = lerp(192.0, 64.0, level);
    *[64u32, 96, 128, 160, 192].iter().min_by_key(|c| (**c as f64 - v).abs() as u32).unwrap_or(&128)
}

pub const PRESETS: &[&str] =
    &["ultrafast", "superfast", "veryfast", "faster", "fast", "medium", "slow", "slower", "veryslow"];

/// CRF range and default for a video codec at a level.
pub fn crf_for(codec: &str, level: u8) -> u32 {
    match codec {
        "h265" => lerp(26.0, 38.0, level),
        "av1" => lerp(30.0, 48.0, level),
        "vp9" => lerp(31.0, 42.0, level),
        _ => lerp(23.0, 34.0, level),
    }
    .round() as u32
}

fn s(o: &mut Options, k: &str, v: impl ToString) {
    o.set(k, v.to_string());
}

/// Every setting for `id` at `level`, with the user's explicit values merged on top.
pub fn effective(id: &str, level: u8, user: &Options) -> Options {
    let mut o = defaults(id, level, user);
    for (k, v) in &user.0 {
        o.set(k.clone(), v.clone());
    }
    o
}

/// Slider-driven defaults. `user` is only consulted where a default depends on another choice (the codec).
pub fn defaults(id: &str, level: u8, user: &Options) -> Options {
    let mut o = Options::new();
    let l = level.min(100);
    match id {
        "jpg" | "webp" | "avif" => {
            s(&mut o, "mode", "quality");
            s(&mut o, "target-size", "");
            s(&mut o, "quality", image_quality(l));
            s(&mut o, "max-width", 0);
            s(&mut o, "max-height", 0);
            match id {
                "jpg" => {
                    s(&mut o, "progressive", true);
                    s(&mut o, "subsampling", "420");
                    s(&mut o, "convert-to", "keep");
                }
                "webp" => {
                    s(&mut o, "lossless", false);
                    s(&mut o, "effort", 4);
                }
                _ => s(&mut o, "speed", 6),
            }
        }
        "png" => {
            s(&mut o, "mode", if png_colors(l).is_some() { "lossy" } else { "lossless" });
            s(&mut o, "target-size", "");
            s(&mut o, "oxipng-level", 2);
            s(&mut o, "colors", png_colors(l).unwrap_or(256));
            s(&mut o, "dither", 100);
            s(&mut o, "max-width", 0);
            s(&mut o, "max-height", 0);
        }
        "gif" => {
            s(&mut o, "mode", "quality");
            s(&mut o, "target-size", "");
            s(&mut o, "lossy", if l < 8 { 0 } else { lerp(20.0, 200.0, l).round() as u32 });
            s(
                &mut o,
                "colors",
                match l {
                    0..=29 => 256,
                    30..=54 => 128,
                    55..=74 => 64,
                    _ => 32,
                },
            );
            s(&mut o, "dither", "none");
            s(&mut o, "optimize", 3);
            s(
                &mut o,
                "keep-every",
                match l {
                    0..=59 => 1,
                    60..=84 => 2,
                    _ => 3,
                },
            );
            s(&mut o, "fps-cap", 0);
            s(
                &mut o,
                "scale",
                match l {
                    0..=84 => 100,
                    85..=94 => 75,
                    _ => 50,
                },
            );
            s(&mut o, "loop", "keep");
        }
        "mp4" | "mov" | "mkv" | "webm" => {
            let webm = id == "webm";
            let codec = user.str("codec").unwrap_or(if webm { "vp9" } else { "h264" }).to_string();
            s(&mut o, "codec", &codec);
            s(&mut o, "mode", "crf");
            s(&mut o, "crf", crf_for(&codec, l));
            s(&mut o, "target-size", "");
            s(&mut o, "preset", "medium");
            s(
                &mut o,
                "max-height",
                match l {
                    0..=39 => 0,
                    40..=69 => 1080,
                    70..=89 => 720,
                    _ => 480,
                },
            );
            s(&mut o, "fps-cap", 0);
            s(
                &mut o,
                "audio",
                match l {
                    0..=24 => "192",
                    25..=59 => "128",
                    60..=84 => "96",
                    _ => "64",
                },
            );
            s(&mut o, "strip-metadata", false);
            s(&mut o, "faststart", true);
        }
        "pdf" => {
            s(&mut o, "mode", "quality");
            s(&mut o, "target-size", "");
            s(&mut o, "preset", crate::pdf::preset_for(l));
            s(&mut o, "dpi", 0);
            s(&mut o, "grayscale", false);
        }
        "mp3" | "m4a" | "ogg" | "opus" | "wav" | "flac" => {
            s(&mut o, "bitrate", audio_bitrate(l));
            s(&mut o, "channels", "keep");
            s(&mut o, "sample-rate", 0);
            s(&mut o, "strip-metadata", false);
        }
        _ => {}
    }
    o
}

fn choice(key: &'static str, label: &'static str, v: &[(&str, &str)]) -> OptionSpec {
    OptionSpec::choice(key, label, v, v[0].0)
}

/// Quality vs fit-to-size mode (images and GIFs); PNG adds the size choice to its own mode list.
fn size_controls(v: &mut Vec<OptionSpec>, with_mode: bool) {
    if with_mode {
        v.push(choice("mode", "Quality mode", &[("quality", "Quality"), ("size", "Fit to size")]));
    }
    v.push(OptionSpec::text("target-size", "Target size (MB)", "", "8").help("Used in Fit to size mode"));
}

fn max_size() -> Vec<OptionSpec> {
    vec![
        OptionSpec::int("max-width", "Max width", 0, 16384, 0).help("0 = keep"),
        OptionSpec::int("max-height", "Max height", 0, 16384, 0).help("0 = keep"),
    ]
}

/// The Advanced controls for a format. `codecs` are the video encoders the installed `FFmpeg` has.
pub fn specs(id: &str, codecs: &[&str]) -> Vec<OptionSpec> {
    let mut v = Vec::new();
    match id {
        "jpg" => {
            size_controls(&mut v, true);
            v.push(OptionSpec::int("quality", "Quality", 1, 100, 75));
            v.push(OptionSpec::bool("progressive", "Progressive", true));
            v.push(choice("subsampling", "Chroma", &[("420", "4:2:0"), ("422", "4:2:2"), ("444", "4:4:4")]));
            v.extend(max_size());
            v.push(choice("convert-to", "Output format", &[("keep", "Keep JPG"), ("webp", "WebP"), ("avif", "AVIF")]));
        }
        "png" => {
            v.push(choice(
                "mode",
                "Mode",
                &[("lossless", "Lossless optimize"), ("lossy", "Lossy palette"), ("size", "Fit to size")],
            ));
            size_controls(&mut v, false);
            v.push(
                OptionSpec::int("oxipng-level", "Optimization level", 1, 6, 2).help("Lossless mode; higher is slower"),
            );
            v.push(OptionSpec::int("colors", "Colors", 2, 256, 256).help("Lossy palette mode"));
            v.push(OptionSpec::int("dither", "Dithering", 0, 100, 100).help("Lossy palette mode; 0 = off"));
            v.extend(max_size());
        }
        "webp" => {
            size_controls(&mut v, true);
            v.push(OptionSpec::int("quality", "Quality", 1, 100, 75));
            v.push(OptionSpec::bool("lossless", "Lossless", false));
            v.push(OptionSpec::int("effort", "Effort", 0, 6, 4).help("Higher is slower and smaller"));
            v.extend(max_size());
        }
        "avif" => {
            size_controls(&mut v, true);
            v.push(OptionSpec::int("quality", "Quality", 1, 100, 75));
            v.push(OptionSpec::int("speed", "Speed", 1, 10, 6).help("Lower is slower and smaller"));
            v.extend(max_size());
        }
        "gif" => {
            size_controls(&mut v, true);
            v.push(OptionSpec::int("lossy", "Lossy", 0, 200, 0).help("Lossy LZW compression (gifsicle)"));
            v.push(OptionSpec::int("colors", "Colors", 2, 256, 256));
            v.push(choice(
                "dither",
                "Dithering",
                &[("none", "None"), ("ordered", "Ordered"), ("floyd", "Floyd-Steinberg")],
            ));
            v.push(choice("optimize", "Optimization", &[("3", "-O3"), ("2", "-O2"), ("1", "-O1")]));
            v.push(choice(
                "keep-every",
                "Drop frames",
                &[("1", "None"), ("2", "Every 2nd"), ("3", "Every 3rd"), ("4", "Every 4th")],
            ));
            v.push(choice(
                "fps-cap",
                "Frame rate cap",
                &[("0", "Keep"), ("30", "30"), ("24", "24"), ("15", "15"), ("10", "10")],
            ));
            v.push(OptionSpec::int("scale", "Scale %", 25, 100, 100));
            v.push(choice("loop", "Loop", &[("keep", "Keep"), ("forever", "Forever"), ("once", "Once")]));
        }
        "mp4" | "mov" | "mkv" | "webm" => {
            let webm = id == "webm";
            let all: &[(&str, &str, &str)] = if webm {
                &[("vp9", "VP9", "libvpx-vp9"), ("av1", "AV1", "libsvtav1")]
            } else {
                &[("h264", "H.264", "libx264"), ("h265", "H.265", "libx265"), ("av1", "AV1", "libsvtav1")]
            };
            let mut cs: Vec<(&str, &str)> = all
                .iter()
                .filter(|(_, _, enc)| codecs.is_empty() || codecs.contains(enc))
                .map(|(i, l, _)| (*i, *l))
                .collect();
            if cs.is_empty() {
                cs.push((all[0].0, all[0].1));
            }
            v.push(choice("codec", "Codec", &cs));
            v.push(choice("mode", "Quality mode", &[("crf", "Quality (CRF)"), ("size", "Target size")]));
            v.push(OptionSpec::int("crf", "CRF", 0, 63, 28).help("Higher is smaller and softer"));
            v.push(OptionSpec::text("target-size", "Target size (MB)", "", "25").help("Used in Target size mode"));
            let presets: Vec<(&str, &str)> = PRESETS.iter().map(|p| (*p, *p)).collect();
            v.push(choice("preset", "Encoder preset", &presets));
            v.push(choice(
                "max-height",
                "Max resolution",
                &[("0", "Keep"), ("1080", "1080p"), ("720", "720p"), ("480", "480p"), ("360", "360p")],
            ));
            v.push(choice("fps-cap", "Frame rate cap", &[("0", "Keep"), ("60", "60"), ("30", "30"), ("24", "24")]));
            v.push(choice(
                "audio",
                "Audio",
                &[
                    ("keep", "Keep"),
                    ("192", "192k"),
                    ("128", "128k"),
                    ("96", "96k"),
                    ("64", "64k"),
                    ("remove", "Remove"),
                ],
            ));
            v.push(OptionSpec::bool("strip-metadata", "Strip metadata", false));
            if !webm && id != "mkv" {
                v.push(OptionSpec::bool("faststart", "Fast start", true));
            }
        }
        "pdf" => {
            size_controls(&mut v, true);
            v.push(choice(
                "preset",
                "Quality preset",
                &[
                    ("prepress", "Prepress (300 dpi)"),
                    ("printer", "Print (300 dpi)"),
                    ("ebook", "Ebook (150 dpi)"),
                    ("screen", "Screen (72 dpi)"),
                ],
            ));
            v.push(
                choice(
                    "dpi",
                    "Image resolution",
                    &[
                        ("0", "Preset default"),
                        ("300", "300 dpi"),
                        ("200", "200 dpi"),
                        ("150", "150 dpi"),
                        ("120", "120 dpi"),
                        ("96", "96 dpi"),
                        ("72", "72 dpi"),
                        ("50", "50 dpi"),
                    ],
                )
                .help("Downsample images to this resolution"),
            );
            v.push(OptionSpec::bool("grayscale", "Grayscale", false));
        }
        "mp3" | "m4a" | "ogg" | "opus" | "wav" | "flac" => {
            if !matches!(id, "wav" | "flac") {
                v.push(choice(
                    "bitrate",
                    "Bitrate",
                    &[
                        ("320", "320k"),
                        ("256", "256k"),
                        ("192", "192k"),
                        ("160", "160k"),
                        ("128", "128k"),
                        ("96", "96k"),
                        ("64", "64k"),
                    ],
                ));
            }
            v.push(choice("channels", "Channels", &[("keep", "Keep"), ("1", "Mono"), ("2", "Stereo")]));
            v.push(choice(
                "sample-rate",
                "Sample rate",
                &[("0", "Keep"), ("48000", "48 kHz"), ("44100", "44.1 kHz"), ("22050", "22 kHz")],
            ));
            v.push(OptionSpec::bool("strip-metadata", "Strip metadata", false));
        }
        _ => {}
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_quality_range() {
        assert_eq!(image_quality(0), 92);
        assert_eq!(image_quality(100), 35);
    }

    #[test]
    fn png_palette_only_at_higher_levels() {
        assert_eq!(png_colors(34), None);
        assert_eq!(png_colors(35), Some(256));
        assert_eq!(png_colors(100), Some(32));
        let d = defaults("png", 10, &Options::new());
        assert_eq!(d.str("mode"), Some("lossless"));
        assert_eq!(defaults("png", 80, &Options::new()).str("mode"), Some("lossy"));
    }

    #[test]
    fn gif_levels_get_stronger() {
        let n = |l: u8, k: &str| defaults("gif", l, &Options::new()).i64_or(k, -1);
        assert_eq!((n(0, "lossy"), n(0, "colors"), n(0, "keep-every"), n(0, "scale")), (0, 256, 1, 100));
        assert_eq!((n(100, "lossy"), n(100, "colors"), n(100, "keep-every"), n(100, "scale")), (200, 32, 3, 50));
        for l in 0..100u8 {
            assert!(n(l + 1, "lossy") >= n(l, "lossy") && n(l + 1, "colors") <= n(l, "colors"));
            assert!(n(l + 1, "scale") <= n(l, "scale") && n(l + 1, "keep-every") >= n(l, "keep-every"));
        }
    }

    #[test]
    fn user_values_override_only_their_key() {
        let user = Options::new().with("colors", "16");
        let e = effective("gif", 50, &user);
        assert_eq!(e.i64_or("colors", 0), 16);
        assert_eq!(e.i64_or("lossy", 0), defaults("gif", 50, &Options::new()).i64_or("lossy", -1));
    }

    #[test]
    fn video_defaults_follow_codec() {
        let d = |l: u8, c: &str| defaults("mp4", l, &Options::new().with("codec", c));
        assert_eq!(d(0, "h264").i64_or("crf", 0), 23);
        assert_eq!(d(100, "h264").i64_or("crf", 0), 34);
        assert_eq!(d(0, "h265").i64_or("crf", 0), 26);
        assert_eq!(defaults("webm", 0, &Options::new()).str("codec"), Some("vp9"));
        assert_eq!(d(75, "h264").i64_or("max-height", 0), 720);
        assert_eq!(d(50, "h264").str("audio"), Some("128"));
    }

    #[test]
    fn audio_bitrate_snaps() {
        assert_eq!(audio_bitrate(0), 192);
        assert_eq!(audio_bitrate(100), 64);
    }

    #[test]
    fn every_compressible_format_has_specs_and_defaults() {
        for id in [
            "jpg", "png", "webp", "avif", "gif", "pdf", "mp4", "mov", "mkv", "webm", "mp3", "m4a", "ogg", "opus",
            "wav", "flac",
        ] {
            let d = defaults(id, 50, &Options::new());
            for sp in specs(id, &[]) {
                assert!(d.str(sp.key).is_some(), "{id}: no default for {}", sp.key);
            }
        }
    }
}
