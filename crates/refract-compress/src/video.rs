use crate::file_len;
use refract_core::{Ctx, Error, Options, Result, tools};
use std::ffi::OsString;
use std::path::Path;

pub fn describe(o: &Options) -> String {
    let mut p = vec![o.str("codec").unwrap_or("h264").to_uppercase()];
    if o.str("mode") == Some("size") {
        p.push(format!("{} MB target", o.str("target-size").unwrap_or("?")));
    } else {
        p.push(format!("CRF {}", o.i64_or("crf", 28)));
    }
    let h = o.i64_or("max-height", 0);
    if h > 0 {
        p.push(format!("max {h}p"));
    }
    let fps = o.i64_or("fps-cap", 0);
    if fps > 0 {
        p.push(format!("max {fps} fps"));
    }
    p.push(match o.str("audio") {
        Some("remove") => "no audio".into(),
        Some("keep") => "audio kept".into(),
        Some(k) => format!("audio {k}k"),
        None => String::new(),
    });
    p.join(", ")
}

fn muxer(id: &str) -> &'static str {
    match id {
        "webm" => "webm",
        "mkv" => "matroska",
        "mov" => "mov",
        _ => "mp4",
    }
}

fn svt_preset(p: &str) -> u32 {
    match p {
        "ultrafast" => 12,
        "superfast" => 11,
        "veryfast" => 10,
        "faster" => 9,
        "fast" => 8,
        "medium" => 6,
        "slow" => 5,
        "slower" => 4,
        _ => 2,
    }
}

fn vp9_cpu(p: &str) -> u32 {
    match p {
        "ultrafast" | "superfast" | "veryfast" => 5,
        "faster" => 4,
        "fast" => 3,
        "medium" => 2,
        "slow" => 1,
        _ => 0,
    }
}

/// Audio bitrate (kbps) the output will use; `None` when audio is removed or copied.
pub(crate) fn audio_kbps(o: &Options) -> Option<f64> {
    match o.str("audio") {
        Some("remove") => Some(0.0),
        Some("keep") | None => None,
        Some(k) => k.parse().ok(),
    }
}

/// `FFmpeg` arguments for one run. `sample` = (start, length) seconds for estimates; `src_fps` is
/// needed for the frame rate cap; `vkbps` switches from CRF to a bitrate target.
pub(crate) fn build_args(
    input: &Path,
    output: &Path,
    id: &str,
    o: &Options,
    sample: Option<(f64, f64)>,
    src_fps: Option<f64>,
    vkbps: Option<u64>,
) -> Vec<OsString> {
    let webm = id == "webm";
    let mut a: Vec<OsString> = Vec::new();
    let mut p = |x: &str| a.push(x.into());
    for x in ["-hide_banner", "-nostdin", "-v", "error", "-progress", "pipe:1", "-nostats", "-y"] {
        p(x);
    }
    if let Some((start, _)) = sample {
        p("-ss");
        p(&format!("{start:.2}"));
    }
    p("-i");
    a.push(input.as_os_str().to_owned());
    let mut p = |x: &str| a.push(x.into());
    if let Some((_, len)) = sample {
        p("-t");
        p(&format!("{len:.2}"));
    }
    let audio = o.str("audio").unwrap_or("128");
    p("-map");
    p("0:v:0");
    if audio != "remove" {
        p("-map");
        p("0:a:0?");
    } else {
        p("-an");
    }
    for x in ["-sn", "-dn"] {
        p(x);
    }
    let preset = o.str("preset").unwrap_or("medium");
    let codec = o.str("codec").unwrap_or(if webm { "vp9" } else { "h264" });
    let crf = o.i64_or("crf", 28).clamp(0, 63).to_string();
    let rate = |p: &mut dyn FnMut(&str)| {
        if let Some(k) = vkbps {
            p("-b:v");
            p(&format!("{k}k"));
            p("-maxrate");
            p(&format!("{}k", (k as f64 * 1.2) as u64));
            p("-bufsize");
            p(&format!("{}k", k * 2));
        }
    };
    match codec {
        "h265" => {
            for x in ["-c:v", "libx265", "-preset", preset, "-pix_fmt", "yuv420p", "-x265-params", "log-level=error"] {
                p(x);
            }
            if !webm && id != "mkv" {
                p("-tag:v");
                p("hvc1");
            }
            if vkbps.is_none() {
                p("-crf");
                p(&crf);
            }
            rate(&mut p);
        }
        "av1" => {
            for x in ["-c:v", "libsvtav1", "-pix_fmt", "yuv420p", "-preset"] {
                p(x);
            }
            p(&svt_preset(preset).to_string());
            if vkbps.is_none() {
                p("-crf");
                p(&crf);
            }
            rate(&mut p);
        }
        "vp9" => {
            for x in ["-c:v", "libvpx-vp9", "-row-mt", "1", "-deadline", "good", "-pix_fmt", "yuv420p", "-cpu-used"] {
                p(x);
            }
            p(&vp9_cpu(preset).to_string());
            if vkbps.is_none() {
                p("-b:v");
                p("0");
                p("-crf");
                p(&crf);
            }
            rate(&mut p);
        }
        _ => {
            for x in ["-c:v", "libx264", "-preset", preset, "-pix_fmt", "yuv420p"] {
                p(x);
            }
            if vkbps.is_none() {
                p("-crf");
                p(&crf);
            }
            rate(&mut p);
        }
    }
    let mut vf = Vec::new();
    let h = o.i64_or("max-height", 0);
    if h > 0 {
        vf.push(format!("scale=-2:'min(ih,{h})'"));
    }
    let cap = o.i64_or("fps-cap", 0);
    if let (true, Some(src)) = (cap > 0, src_fps)
        && src > cap as f64 + 0.01
    {
        vf.push(format!("fps={cap}"));
    }
    if !vf.is_empty() {
        p("-vf");
        p(&vf.join(","));
    }
    match audio {
        "remove" => {}
        "keep" if !webm => {
            p("-c:a");
            p("copy");
        }
        other => {
            let k = other.parse::<u32>().unwrap_or(128);
            p("-c:a");
            p(if webm { "libopus" } else { "aac" });
            p("-b:a");
            p(&format!("{k}k"));
        }
    }
    if o.bool_or("strip-metadata", false) {
        p("-map_metadata");
        p("-1");
        p("-map_chapters");
        p("-1");
    }
    if matches!(id, "mp4" | "mov") && o.bool_or("faststart", true) {
        p("-movflags");
        p("+faststart");
    }
    p("-f");
    p(muxer(id));
    a.push(output.as_os_str().to_owned());
    a
}

/// Video bitrate (kbps) that makes a file of `target_mb` (decimal MB) given its duration and audio bitrate.
pub(crate) fn video_kbps_for_size(target_mb: f64, duration_s: f64, audio_kbps: f64) -> Result<u64> {
    if duration_s.is_nan() || duration_s <= 0.0 {
        return Err(Error::other("the video length is unknown, so a target size cannot be used"));
    }
    let video = target_mb * 1_000_000.0 * 8.0 * 0.97 / 1000.0 / duration_s - audio_kbps;
    if video < 30.0 {
        return Err(Error::other(format!(
            "{target_mb} MB is too small for {duration_s:.0} s of video; try a larger size"
        )));
    }
    Ok(video.floor() as u64)
}

/// Bitrate for size mode, or `None` in CRF mode.
fn size_bitrate(o: &Options, duration: Option<f64>) -> Result<Option<u64>> {
    if o.str("mode") != Some("size") {
        return Ok(None);
    }
    let mb: f64 = o
        .str("target-size")
        .and_then(|s| s.trim().parse().ok())
        .filter(|v: &f64| v.is_finite() && *v > 0.0)
        .ok_or_else(|| Error::other("enter a target size in MB"))?;
    let d = duration.ok_or_else(|| Error::other("could not read the video length for a target size"))?;
    video_kbps_for_size(mb, d, audio_kbps(o).unwrap_or(128.0)).map(Some)
}

pub fn compress(
    input: &Path,
    output: &Path,
    id: &str,
    o: &Options,
    sample: Option<(f64, f64)>,
    full: Option<f64>,
    ctx: &Ctx,
) -> Result<()> {
    let ffmpeg = tools::find("ffmpeg")
        .ok_or_else(|| Error::tool("FFmpeg", "FFmpeg is needed to compress videos. Install it from Settings."))?;
    let duration = full.or_else(|| refract_external::probe_duration(input, ctx));
    let total = sample.map(|s| s.1).or(duration);
    let vkbps = size_bitrate(o, duration)?;
    let fps = (o.i64_or("fps-cap", 0) > 0).then(|| crate::gif::source_fps(input, ctx));
    ctx.check_cancel()?;
    refract_external::run_ffmpeg(&ffmpeg, &build_args(input, output, id, o, sample, fps, vkbps), ctx, total)
}

/// Seconds of video encoded for an estimate.
const SAMPLE_SECS: f64 = 4.0;

pub fn estimate(input: &Path, out: &Path, id: &str, o: &Options, ctx: &Ctx) -> Result<u64> {
    let dur = refract_external::probe_duration(input, ctx);
    match dur {
        Some(d) if d > SAMPLE_SECS * 2.0 => {
            compress(input, out, id, o, Some((d / 2.0 - SAMPLE_SECS / 2.0, SAMPLE_SECS)), Some(d), ctx)?;
            Ok((file_len(out)? as f64 * d / SAMPLE_SECS) as u64)
        }
        _ => {
            compress(input, out, id, o, None, dur, ctx)?;
            file_len(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::effective;

    fn args(
        id: &str,
        level: u8,
        user: &Options,
        sample: Option<(f64, f64)>,
        fps: Option<f64>,
        vk: Option<u64>,
    ) -> Vec<String> {
        let o = effective(id, level, user);
        build_args(Path::new("in.mp4"), Path::new("out.x"), id, &o, sample, fps, vk)
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect()
    }
    fn has(a: &[String], seq: &[&str]) -> bool {
        a.windows(seq.len()).any(|w| w.iter().zip(seq).all(|(x, y)| x == y))
    }
    fn none() -> Options {
        Options::new()
    }

    #[test]
    fn h264_defaults() {
        let a = args("mp4", 50, &none(), None, None, None);
        assert!(has(&a, &["-c:v", "libx264", "-preset", "medium"]));
        assert!(has(&a, &["-crf", "29"]));
        assert!(has(&a, &["-vf", "scale=-2:'min(ih,1080)'"]));
        assert!(has(&a, &["-c:a", "aac", "-b:a", "128k"]));
        assert!(has(&a, &["-movflags", "+faststart", "-f", "mp4"]));
    }

    #[test]
    fn codecs() {
        let u = |c: &str| Options::new().with("codec", c);
        let a = args("mp4", 0, &u("h265"), None, None, None);
        assert!(has(&a, &["-c:v", "libx265"]) && has(&a, &["-tag:v", "hvc1"]) && has(&a, &["-crf", "26"]));
        let a = args("mkv", 0, &u("av1"), None, None, None);
        assert!(has(&a, &["-c:v", "libsvtav1"]) && has(&a, &["-preset", "6"]) && has(&a, &["-crf", "30"]));
        assert!(has(&a, &["-f", "matroska"]) && !a.contains(&"-movflags".to_string()));
        let a = args("webm", 0, &none(), None, None, None);
        assert!(
            has(&a, &["-c:v", "libvpx-vp9"])
                && has(&a, &["-b:v", "0"])
                && has(&a, &["-crf", "31"])
                && has(&a, &["-c:a", "libopus"])
        );
    }

    #[test]
    fn options_change_args() {
        let u = Options::new()
            .with("preset", "veryslow")
            .with("max-height", "0")
            .with("fps-cap", "30")
            .with("audio", "remove")
            .with("strip-metadata", "true")
            .with("faststart", "false");
        let a = args("mp4", 50, &u, None, Some(60.0), None);
        assert!(has(&a, &["-preset", "veryslow"]) && has(&a, &["-vf", "fps=30"]) && a.contains(&"-an".to_string()));
        assert!(
            has(&a, &["-map_metadata", "-1"])
                && !a.contains(&"-movflags".to_string())
                && !a.contains(&"-c:a".to_string())
        );
        // fps cap above the source rate adds nothing
        assert!(!args("mp4", 50, &u, None, Some(24.0), None).contains(&"-vf".to_string()));
        let keep = Options::new().with("audio", "keep");
        assert!(has(&args("mp4", 0, &keep, None, None, None), &["-c:a", "copy"]));
    }

    #[test]
    fn size_mode_and_sample() {
        let a = args("mp4", 50, &none(), Some((10.0, 4.0)), None, Some(1000));
        assert!(has(&a, &["-ss", "10.00", "-i", "in.mp4", "-t", "4.00"]));
        assert!(
            has(&a, &["-b:v", "1000k", "-maxrate", "1200k", "-bufsize", "2000k"]) && !a.contains(&"-crf".to_string())
        );
        let o = effective("mp4", 50, &Options::new().with("mode", "size").with("target-size", "8"));
        assert_eq!(size_bitrate(&o, Some(60.0)).unwrap(), Some(906));
        assert!(size_bitrate(&o, None).is_err());
        assert_eq!(size_bitrate(&effective("mp4", 50, &none()), None).unwrap(), None);
        let bad = effective("mp4", 50, &Options::new().with("mode", "size").with("target-size", "x"));
        assert!(size_bitrate(&bad, Some(10.0)).is_err());
    }

    #[test]
    fn size_math() {
        assert_eq!(video_kbps_for_size(10.0, 100.0, 0.0).unwrap(), 776);
        assert!(video_kbps_for_size(1.0, 3600.0, 128.0).is_err());
        assert!(video_kbps_for_size(8.0, 0.0, 0.0).is_err());
    }

    #[test]
    fn description() {
        let o = effective("mp4", 100, &none());
        assert_eq!(describe(&o), "H264, CRF 34, max 480p, audio 64k");
    }
}
