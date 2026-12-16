use crate::GifSettings;
use refract_core::{Ctx, Error, Result, tools};
use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;

pub fn describe(s: &GifSettings) -> String {
    let mut parts = Vec::new();
    if s.lossy > 0 {
        parts.push(format!("lossy {}", s.lossy));
    }
    parts.push(format!("{} colors", s.colors));
    if s.keep_every > 1 {
        parts.push(format!("every {} frame", ordinal(s.keep_every)));
    }
    if s.scale < 100 {
        parts.push(format!("{}% size", s.scale));
    }
    parts.join(", ")
}

fn ordinal(n: u32) -> String {
    match n {
        2 => "2nd".into(),
        3 => "3rd".into(),
        n => format!("{n}th"),
    }
}

/// gifsicle command line (without the program).
pub(crate) fn gifsicle_args(input: &Path, output: &Path, s: &GifSettings) -> Vec<OsString> {
    let mut a: Vec<OsString> = vec!["--no-warnings".into(), "-O3".into()];
    if s.lossy > 0 {
        a.push(format!("--lossy={}", s.lossy).into());
    }
    if s.colors < 256 {
        a.push("--colors".into());
        a.push(s.colors.to_string().into());
    }
    if s.scale < 100 {
        a.push(format!("--scale={}", s.scale as f64 / 100.0).into());
    }
    a.push(input.as_os_str().to_owned());
    a.push("-o".into());
    a.push(output.as_os_str().to_owned());
    a
}

/// FFmpeg filter graph: fewer frames, smaller, palette with `colors` entries.
pub(crate) fn ffmpeg_filter(s: &GifSettings, src_fps: f64, colors: u32) -> String {
    let mut f = Vec::new();
    if s.keep_every > 1 {
        f.push(format!("fps={:.3}", (src_fps / s.keep_every as f64).max(1.0)));
    }
    if s.scale < 100 {
        f.push(format!("scale=trunc(iw*{}/2)*2:-2:flags=lanczos", s.scale as f64 / 100.0));
    }
    f.push(format!("split[a][b];[a]palettegen=max_colors={colors}[p];[b][p]paletteuse=dither=bayer:bayer_scale=3"));
    // the first element may need a leading comma-free join
    let (pre, last) = f.split_at(f.len() - 1);
    if pre.is_empty() { last[0].clone() } else { format!("{},{}", pre.join(","), last[0]) }
}

fn source_fps(input: &Path, ctx: &Ctx) -> f64 {
    let Some(probe) = tools::find("ffprobe") else { return 15.0 };
    let mut cmd = tools::command(&probe);
    cmd.args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=avg_frame_rate", "-of", "csv=p=0"])
        .arg(input);
    let Ok(out) = tools::run("FFprobe", cmd, ctx.cancel_token()) else { return 15.0 };
    let text = String::from_utf8_lossy(&out.stdout);
    let line = text.lines().next().unwrap_or("").trim();
    parse_rate(line).unwrap_or(15.0)
}

pub(crate) fn parse_rate(s: &str) -> Option<f64> {
    let v = match s.split_once('/') {
        Some((n, d)) => n.parse::<f64>().ok()? / d.parse::<f64>().ok().filter(|d| *d != 0.0)?,
        None => s.parse::<f64>().ok()?,
    };
    (v.is_finite() && v > 0.0).then_some(v)
}

fn ffmpeg_gif(input: &Path, output: &Path, s: &GifSettings, colors: u32, ctx: &Ctx) -> Result<()> {
    let ffmpeg = tools::find("ffmpeg").ok_or_else(|| {
        Error::tool("FFmpeg", "FFmpeg or Gifsicle is needed to compress GIFs. Install one from Settings.")
    })?;
    let fps = if s.keep_every > 1 { source_fps(input, ctx) } else { 15.0 };
    let mut cmd = tools::command(&ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-v", "error", "-y", "-i"])
        .arg(input)
        .arg("-vf")
        .arg(ffmpeg_filter(s, fps, colors))
        .args(["-loop", "0", "-f", "gif"])
        .arg(output);
    tools::run("FFmpeg", cmd, ctx.cancel_token()).map(|_| ())
}

pub fn compress(input: &Path, output: &Path, s: &GifSettings, ctx: &Ctx) -> Result<()> {
    ctx.progress(0.05);
    let Some(gifsicle) = tools::find("gifsicle") else {
        // Fallback: palettegen with fewer colors and bayer dithering, plus frame dropping and scaling.
        return ffmpeg_gif(input, output, s, s.colors, ctx);
    };
    let mut src = input.to_path_buf();
    if s.keep_every > 1 && tools::find("ffmpeg").is_some() {
        // Dropping frames while keeping the timing is done by FFmpeg's fps filter first.
        let pre = ctx.scratch.join("frames-dropped.gif");
        let only_frames = GifSettings { scale: 100, ..*s };
        ffmpeg_gif(input, &pre, &only_frames, 256, ctx)?;
        src = pre;
    }
    ctx.progress(0.5);
    let mut cmd = tools::command(&gifsicle);
    cmd.args(gifsicle_args(&src, output, s)).stdin(Stdio::null());
    tools::run("Gifsicle", cmd, ctx.cancel_token())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gif_settings;

    fn strs(v: Vec<OsString>) -> Vec<String> {
        v.into_iter().map(|s| s.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn gifsicle_args_follow_settings() {
        let a = strs(gifsicle_args(Path::new("in.gif"), Path::new("out.gif"), &gif_settings(100)));
        assert!(a.contains(&"-O3".into()));
        assert!(a.contains(&"--lossy=200".into()));
        assert!(a.windows(2).any(|w| w[0] == "--colors" && w[1] == "32"));
        assert!(a.contains(&"--scale=0.5".into()));
        assert_eq!(&a[a.len() - 3..], ["in.gif", "-o", "out.gif"]);
        let light = strs(gifsicle_args(Path::new("a"), Path::new("b"), &gif_settings(0)));
        assert!(!light.iter().any(|s| s.starts_with("--lossy") || s == "--colors" || s.starts_with("--scale")));
    }

    #[test]
    fn ffmpeg_filter_graph() {
        let s = gif_settings(100);
        let f = ffmpeg_filter(&s, 30.0, 32);
        assert!(f.starts_with("fps=10.000,scale=trunc(iw*0.5/2)*2:-2:flags=lanczos,split"));
        assert!(f.contains("palettegen=max_colors=32"));
        let plain = ffmpeg_filter(&gif_settings(0), 15.0, 256);
        assert!(plain.starts_with("split[a][b]"));
    }

    #[test]
    fn rates() {
        assert_eq!(parse_rate("30/1"), Some(30.0));
        assert_eq!(parse_rate("0/0"), None);
        assert!((parse_rate("30000/1001").unwrap() - 29.97).abs() < 0.01);
    }

    #[test]
    fn descriptions() {
        assert_eq!(describe(&gif_settings(0)), "256 colors");
        assert_eq!(describe(&gif_settings(100)), "lossy 200, 32 colors, every 3rd frame, 50% size");
    }
}
