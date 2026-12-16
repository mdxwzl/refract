use refract_core::{Ctx, Error, Options, Result, tools};
use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;

pub fn describe(o: &Options) -> String {
    let mut parts = Vec::new();
    if o.i64_or("lossy", 0) > 0 {
        parts.push(format!("lossy {}", o.i64_or("lossy", 0)));
    }
    parts.push(format!("{} colors", o.i64_or("colors", 256)));
    let k = o.i64_or("keep-every", 1);
    if k > 1 {
        parts.push(format!("every {} frame", ordinal(k)));
    }
    let cap = o.i64_or("fps-cap", 0);
    if cap > 0 {
        parts.push(format!("max {cap} fps"));
    }
    let sc = o.i64_or("scale", 100);
    if sc < 100 {
        parts.push(format!("{sc}% size"));
    }
    parts.join(", ")
}

fn ordinal(n: i64) -> String {
    match n {
        2 => "2nd".into(),
        3 => "3rd".into(),
        n => format!("{n}th"),
    }
}

/// gifsicle command line (without the program).
pub(crate) fn gifsicle_args(input: &Path, output: &Path, o: &Options) -> Vec<OsString> {
    let mut a: Vec<OsString> =
        vec!["--no-warnings".into(), format!("-O{}", o.i64_or("optimize", 3).clamp(1, 3)).into()];
    let lossy = o.i64_or("lossy", 0).clamp(0, 200);
    if lossy > 0 {
        a.push(format!("--lossy={lossy}").into());
    }
    let colors = o.i64_or("colors", 256).clamp(2, 256);
    if colors < 256 {
        a.push("--colors".into());
        a.push(colors.to_string().into());
        match o.str("dither") {
            Some("ordered") => a.push("--dither=ordered".into()),
            Some("floyd") => a.push("--dither".into()),
            _ => {}
        }
    }
    let scale = o.i64_or("scale", 100).clamp(10, 100);
    if scale < 100 {
        a.push(format!("--scale={}", scale as f64 / 100.0).into());
    }
    match o.str("loop") {
        Some("forever") => a.push("--loopcount".into()),
        Some("once") => a.push("--no-loopcount".into()),
        _ => {}
    }
    a.push(input.as_os_str().to_owned());
    a.push("-o".into());
    a.push(output.as_os_str().to_owned());
    a
}

/// Frame rate after dropping frames and applying the cap; `None` = unchanged.
pub(crate) fn target_fps(o: &Options, src_fps: f64) -> Option<f64> {
    let k = o.i64_or("keep-every", 1).clamp(1, 4) as f64;
    let cap = o.i64_or("fps-cap", 0) as f64;
    let mut fps = src_fps / k;
    if cap > 0.0 {
        fps = fps.min(cap);
    }
    (fps < src_fps - 0.01).then_some(fps.max(1.0))
}

/// FFmpeg filter graph: fewer frames, smaller, palette with `colors` entries.
pub(crate) fn ffmpeg_filter(o: &Options, src_fps: f64, colors: u32, scale: bool) -> String {
    let mut f = Vec::new();
    if let Some(fps) = target_fps(o, src_fps) {
        f.push(format!("fps={fps:.3}"));
    }
    let sc = o.i64_or("scale", 100);
    if scale && sc < 100 {
        f.push(format!("scale=trunc(iw*{}/2)*2:-2:flags=lanczos", sc as f64 / 100.0));
    }
    let dither = match o.str("dither") {
        Some("floyd") => "floyd_steinberg",
        Some("ordered") => "bayer:bayer_scale=3",
        _ if colors >= 256 => "bayer:bayer_scale=3",
        _ => "none",
    };
    f.push(format!("split[a][b];[a]palettegen=max_colors={colors}[p];[b][p]paletteuse=dither={dither}"));
    let (pre, last) = f.split_at(f.len() - 1);
    if pre.is_empty() { last[0].clone() } else { format!("{},{}", pre.join(","), last[0]) }
}

pub(crate) fn source_fps(input: &Path, ctx: &Ctx) -> f64 {
    let Some(probe) = tools::find("ffprobe") else { return 15.0 };
    let mut cmd = tools::command(&probe);
    cmd.args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=avg_frame_rate", "-of", "csv=p=0"])
        .arg(input);
    let Ok(out) = tools::run("FFprobe", cmd, ctx.cancel_token()) else { return 15.0 };
    let text = String::from_utf8_lossy(&out.stdout);
    parse_rate(text.lines().next().unwrap_or("").trim()).unwrap_or(15.0)
}

pub(crate) fn parse_rate(s: &str) -> Option<f64> {
    let v = match s.split_once('/') {
        Some((n, d)) => n.parse::<f64>().ok()? / d.parse::<f64>().ok().filter(|d| *d != 0.0)?,
        None => s.parse::<f64>().ok()?,
    };
    (v.is_finite() && v > 0.0).then_some(v)
}

fn ffmpeg_gif(input: &Path, output: &Path, o: &Options, colors: u32, scale: bool, ctx: &Ctx) -> Result<()> {
    let ffmpeg = tools::find("ffmpeg").ok_or_else(|| {
        Error::tool("FFmpeg", "FFmpeg or Gifsicle is needed to compress GIFs. Install one from Settings.")
    })?;
    let fps = source_fps(input, ctx);
    let mut cmd = tools::command(&ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-v", "error", "-y", "-i"])
        .arg(input)
        .arg("-vf")
        .arg(ffmpeg_filter(o, fps, colors, scale))
        .args(["-loop", if o.str("loop") == Some("once") { "-1" } else { "0" }, "-f", "gif"])
        .arg(output);
    tools::run("FFmpeg", cmd, ctx.cancel_token()).map(|_| ())
}

pub fn compress(input: &Path, output: &Path, o: &Options, ctx: &Ctx) -> Result<()> {
    ctx.progress(0.05);
    let Some(gifsicle) = tools::find("gifsicle") else {
        // Fallback: palettegen with fewer colors, frame dropping and scaling in one FFmpeg pass.
        return ffmpeg_gif(input, output, o, o.i64_or("colors", 256).clamp(2, 256) as u32, true, ctx);
    };
    let mut src = input.to_path_buf();
    let wants_fps = o.i64_or("keep-every", 1) > 1 || o.i64_or("fps-cap", 0) > 0;
    if wants_fps && tools::find("ffmpeg").is_some() {
        // Dropping frames while keeping the timing is done by FFmpeg's fps filter first.
        let pre = ctx.scratch.join("frames-dropped.gif");
        ffmpeg_gif(input, &pre, o, 256, false, ctx)?;
        src = pre;
    }
    ctx.progress(0.5);
    let mut cmd = tools::command(&gifsicle);
    cmd.args(gifsicle_args(&src, output, o)).stdin(Stdio::null());
    tools::run("Gifsicle", cmd, ctx.cancel_token())?;
    Ok(())
}

/// GIFs above this size are estimated on a run of their first frames, then scaled up.
const SAMPLE_BYTES: u64 = 2_500_000;

/// Number of frames gifsicle reports for a GIF.
fn frame_count(gifsicle: &Path, input: &Path, ctx: &Ctx) -> Option<u64> {
    let mut cmd = tools::command(gifsicle);
    cmd.arg("--info").arg(input).stdin(Stdio::null());
    let out = tools::run("Gifsicle", cmd, ctx.cancel_token()).ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text.lines().next()?;
    first.split_whitespace().rev().nth(1)?.parse().ok()
}

/// Estimated size: small GIFs are compressed for real, large ones on a sample of consecutive frames
/// (whole GIFs can take tens of seconds per run).
pub fn estimate(input: &Path, output: &Path, o: &Options, ctx: &Ctx) -> Result<u64> {
    let size = crate::file_len(input)?;
    let gifsicle = tools::find("gifsicle");
    let frames = match &gifsicle {
        Some(g) if size > SAMPLE_BYTES => frame_count(g, input, ctx),
        _ => None,
    };
    let (Some(g), Some(frames)) = (gifsicle, frames.filter(|n| *n > 8)) else {
        compress(input, output, o, ctx)?;
        return crate::file_len(output);
    };
    let take = ((frames as f64 * SAMPLE_BYTES as f64 / size as f64).ceil() as u64).clamp(8, frames);
    let sample = ctx.scratch.join("sample.gif");
    let mut cmd = tools::command(&g);
    cmd.arg("--no-warnings").arg(input).arg(format!("#0-{}", take - 1)).arg("-o").arg(&sample).stdin(Stdio::null());
    tools::run("Gifsicle", cmd, ctx.cancel_token())?;
    ctx.check_cancel()?;
    compress(&sample, output, o, ctx)?;
    let ratio = crate::file_len(output)? as f64 / crate::file_len(&sample)?.max(1) as f64;
    Ok((size as f64 * ratio).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::effective;

    fn strs(v: Vec<OsString>) -> Vec<String> {
        v.into_iter().map(|s| s.to_string_lossy().into_owned()).collect()
    }
    fn eff(l: u8) -> Options {
        effective("gif", l, &Options::new())
    }

    #[test]
    fn gifsicle_args_follow_settings() {
        let a = strs(gifsicle_args(Path::new("in.gif"), Path::new("out.gif"), &eff(100)));
        assert!(a.contains(&"-O3".into()) && a.contains(&"--lossy=200".into()) && a.contains(&"--scale=0.5".into()));
        assert!(a.windows(2).any(|w| w[0] == "--colors" && w[1] == "32"));
        assert_eq!(&a[a.len() - 3..], ["in.gif", "-o", "out.gif"]);
        let light = strs(gifsicle_args(Path::new("a"), Path::new("b"), &eff(0)));
        assert!(!light.iter().any(|s| s.starts_with("--lossy") || s == "--colors" || s.starts_with("--scale")));
    }

    #[test]
    fn dither_loop_and_optimize() {
        let o = eff(50).merged(&Options::new().with("dither", "floyd").with("loop", "once").with("optimize", "1"));
        let a = strs(gifsicle_args(Path::new("a"), Path::new("b"), &o));
        assert!(a.contains(&"-O1".into()) && a.contains(&"--dither".into()) && a.contains(&"--no-loopcount".into()));
        let o = eff(50).merged(&Options::new().with("dither", "ordered").with("loop", "forever"));
        let a = strs(gifsicle_args(Path::new("a"), Path::new("b"), &o));
        assert!(a.contains(&"--dither=ordered".into()) && a.contains(&"--loopcount".into()));
        // dither only matters when colors are reduced
        let o = eff(0).merged(&Options::new().with("dither", "floyd"));
        assert!(!strs(gifsicle_args(Path::new("a"), Path::new("b"), &o)).contains(&"--dither".into()));
    }

    #[test]
    fn fps_math() {
        let o = Options::new().with("keep-every", "2");
        assert_eq!(target_fps(&o, 30.0), Some(15.0));
        let o = Options::new().with("keep-every", "1").with("fps-cap", "10");
        assert_eq!(target_fps(&o, 30.0), Some(10.0));
        assert_eq!(target_fps(&o, 8.0), None);
        assert_eq!(target_fps(&Options::new(), 30.0), None);
        let o = Options::new().with("keep-every", "3").with("fps-cap", "24");
        assert_eq!(target_fps(&o, 30.0), Some(10.0));
    }

    #[test]
    fn ffmpeg_filter_graph() {
        let f = ffmpeg_filter(&eff(100), 30.0, 32, true);
        assert!(f.starts_with("fps=10.000,scale=trunc(iw*0.5/2)*2:-2:flags=lanczos,split"));
        assert!(f.contains("palettegen=max_colors=32") && f.contains("dither=none"));
        assert!(ffmpeg_filter(&eff(0), 15.0, 256, true).starts_with("split[a][b]"));
        let o = eff(50).merged(&Options::new().with("dither", "floyd"));
        assert!(ffmpeg_filter(&o, 15.0, 64, true).contains("dither=floyd_steinberg"));
    }

    #[test]
    fn rates_and_descriptions() {
        assert_eq!(parse_rate("30/1"), Some(30.0));
        assert_eq!(parse_rate("0/0"), None);
        assert_eq!(describe(&eff(0)), "256 colors");
        assert_eq!(describe(&eff(100)), "lossy 200, 32 colors, every 3rd frame, 50% size");
    }
}
