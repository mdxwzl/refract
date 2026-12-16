use crate::{VideoSettings, file_len};
use refract_core::{Ctx, Error, Result, tools};
use std::ffi::OsString;
use std::path::Path;

pub fn describe(s: &VideoSettings) -> String {
    let res = s.max_height.map(|h| format!(", max {h}p")).unwrap_or_default();
    format!("CRF {}{res}, audio {}k", s.crf, s.audio_kbps)
}

fn muxer(webm: bool, output: &Path) -> &'static str {
    if webm {
        return "webm";
    }
    match output.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("mkv") => "matroska",
        Some("mov") => "mov",
        _ => "mp4",
    }
}

/// FFmpeg arguments for one compression run; `sample` = (start, length) seconds for estimates.
pub(crate) fn build_args(
    input: &Path,
    output: &Path,
    s: &VideoSettings,
    webm: bool,
    sample: Option<(f64, f64)>,
) -> Vec<OsString> {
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
    for x in ["-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn"] {
        p(x);
    }
    if webm {
        for x in ["-c:v", "libvpx-vp9", "-b:v", "0", "-crf"] {
            p(x);
        }
        p(&s.crf.to_string());
        for x in ["-row-mt", "1", "-deadline", "good", "-cpu-used", "2", "-pix_fmt", "yuv420p", "-c:a", "libopus"] {
            p(x);
        }
    } else {
        for x in ["-c:v", "libx264", "-crf"] {
            p(x);
        }
        p(&s.crf.to_string());
        for x in ["-preset", "medium", "-pix_fmt", "yuv420p", "-c:a", "aac"] {
            p(x);
        }
    }
    p("-b:a");
    p(&format!("{}k", s.audio_kbps));
    if let Some(h) = s.max_height {
        p("-vf");
        p(&format!("scale=-2:'min(ih,{h})'"));
    }
    if !webm && muxer(false, output) != "matroska" {
        p("-movflags");
        p("+faststart");
    }
    p("-f");
    p(muxer(webm, output));
    a.push(output.as_os_str().to_owned());
    a
}

pub fn compress(
    input: &Path,
    output: &Path,
    s: &VideoSettings,
    webm: bool,
    sample: Option<(f64, f64)>,
    ctx: &Ctx,
) -> Result<()> {
    let ffmpeg = tools::find("ffmpeg")
        .ok_or_else(|| Error::tool("FFmpeg", "FFmpeg is needed to compress videos. Install it from Settings."))?;
    let total = match sample {
        Some((_, len)) => Some(len),
        None => refract_external::probe_duration(input, ctx),
    };
    ctx.check_cancel()?;
    refract_external::run_ffmpeg(&ffmpeg, &build_args(input, output, s, webm, sample), ctx, total)
}

/// Seconds of video encoded for an estimate.
const SAMPLE_SECS: f64 = 4.0;

pub fn estimate(input: &Path, out: &Path, s: &VideoSettings, webm: bool, ctx: &Ctx) -> Result<u64> {
    let dur = refract_external::probe_duration(input, ctx);
    match dur {
        Some(d) if d > SAMPLE_SECS * 2.0 => {
            compress(input, out, s, webm, Some((d / 2.0 - SAMPLE_SECS / 2.0, SAMPLE_SECS)), ctx)?;
            Ok((file_len(out)? as f64 * d / SAMPLE_SECS) as u64)
        }
        _ => {
            compress(input, out, s, webm, None, ctx)?;
            file_len(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_settings;

    fn args(webm: bool, level: u8, out: &str, sample: Option<(f64, f64)>) -> Vec<String> {
        build_args(Path::new("in.mp4"), Path::new(out), &video_settings(level, webm), webm, sample)
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect()
    }
    fn has(a: &[String], seq: &[&str]) -> bool {
        a.windows(seq.len()).any(|w| w.iter().zip(seq).all(|(x, y)| x == y))
    }

    #[test]
    fn h264_args() {
        let a = args(false, 50, "out.mp4", None);
        assert!(has(&a, &["-c:v", "libx264", "-crf", "29"]));
        assert!(has(&a, &["-vf", "scale=-2:'min(ih,1080)'"]));
        assert!(has(&a, &["-movflags", "+faststart", "-f", "mp4"]));
        assert!(has(&a, &["-b:a", "128k"]));
    }

    #[test]
    fn webm_and_mkv_and_sample() {
        let w = args(true, 0, "o.webm", None);
        assert!(has(&w, &["-c:v", "libvpx-vp9", "-b:v", "0", "-crf", "31"]));
        assert!(!w.contains(&"-vf".to_string()));
        assert!(has(&args(false, 0, "o.mkv", None), &["-f", "matroska"]));
        let s = args(false, 0, "o.mp4", Some((10.0, 4.0)));
        assert!(has(&s, &["-ss", "10.00", "-i", "in.mp4", "-t", "4.00"]));
    }

    #[test]
    fn description() {
        assert_eq!(describe(&video_settings(100, false)), "CRF 34, max 480p, audio 96k");
        assert_eq!(describe(&video_settings(0, false)), "CRF 23, audio 160k");
    }
}
