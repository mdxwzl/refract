use refract_core::{Ctx, Error, Options, Result, tools};
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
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

/// `FFmpeg` filter graph: fewer frames, smaller, palette with `colors` entries.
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

/// For a large GIF: a copy of its first frames (about `SAMPLE_BYTES`), written into the scratch directory.
fn make_sample(input: &Path, size: u64, ctx: &Ctx) -> Result<Option<PathBuf>> {
    let Some(g) = tools::find("gifsicle") else { return Ok(None) };
    if size <= SAMPLE_BYTES {
        return Ok(None);
    }
    let Some(frames) = frame_count(&g, input, ctx).filter(|n| *n > 8) else { return Ok(None) };
    let take = ((frames as f64 * SAMPLE_BYTES as f64 / size as f64).ceil() as u64).clamp(8, frames);
    let sample = ctx.scratch.join("sample.gif");
    let mut cmd = tools::command(&g);
    cmd.arg("--no-warnings").arg(input).arg(format!("#0-{}", take - 1)).arg("-o").arg(&sample).stdin(Stdio::null());
    tools::run("Gifsicle", cmd, ctx.cancel_token())?;
    ctx.check_cancel()?;
    Ok(Some(sample))
}

/// Estimated size: small GIFs are compressed for real, large ones on a sample of consecutive frames
/// (whole GIFs can take tens of seconds per run).
pub fn estimate(input: &Path, output: &Path, o: &Options, ctx: &Ctx) -> Result<u64> {
    let size = crate::file_len(input)?;
    if let Some(target) = crate::target_bytes(o)?.filter(|t| size > *t) {
        // Fit-to-size ends at the target when the strongest settings can get there, else at their size.
        let strongest = step_options(o, ladder(false).last().expect("ladder is never empty"));
        return Ok(estimate_plain(input, size, output, &strongest, ctx)?.max(target));
    }
    estimate_plain(input, size, output, o, ctx)
}

fn estimate_plain(input: &Path, size: u64, output: &Path, o: &Options, ctx: &Ctx) -> Result<u64> {
    let Some(sample) = make_sample(input, size, ctx)? else {
        compress(input, output, o, ctx)?;
        return crate::file_len(output);
    };
    compress(&sample, output, o, ctx)?;
    let ratio = crate::file_len(output)? as f64 / crate::file_len(&sample)?.max(1) as f64;
    Ok((size as f64 * ratio).round() as u64)
}

/// One rung of the fit-to-size ladder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Step {
    pub lossy: i64,
    pub colors: i64,
    pub scale: i64,
    pub keep_every: i64,
}

/// Settings from light to strong: more lossy, then fewer colors, then smaller, then dropped frames.
pub(crate) fn ladder(can_drop_frames: bool) -> Vec<Step> {
    let st = |lossy, colors, scale, keep_every| Step { lossy, colors, scale, keep_every };
    let mut v = vec![st(0, 256, 100, 1)];
    v.extend([20, 40, 60, 80, 100, 130, 160, 200].map(|l| st(l, 256, 100, 1)));
    v.extend([224, 192, 160, 128, 96, 64, 48, 32].map(|c| st(200, c, 100, 1)));
    v.extend([90, 80, 70, 60, 50, 40].map(|sc| st(200, 32, sc, 1)));
    if can_drop_frames {
        v.push(st(200, 32, 40, 2));
    }
    v
}

pub(crate) fn step_options(o: &Options, s: &Step) -> Options {
    o.merged(
        &Options::new()
            .with("lossy", s.lossy.to_string())
            .with("colors", s.colors.to_string())
            .with("scale", s.scale.to_string())
            .with("keep-every", s.keep_every.to_string()),
    )
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

/// Predicted output size per ladder step: from a run on a sample of the frames for big GIFs, a real run otherwise.
struct Predictor<'a> {
    input: &'a Path,
    size: u64,
    sample: Option<(PathBuf, u64)>,
    o: &'a Options,
    steps: &'a [Step],
    ctx: &'a Ctx<'a>,
    cache: HashMap<usize, u64>,
}

impl Predictor<'_> {
    fn sampled(&self) -> bool {
        self.sample.is_some()
    }
    fn real_path(&self, i: usize) -> PathBuf {
        self.ctx.scratch.join(format!("step{i}.gif"))
    }
    fn predict(&mut self, i: usize) -> Result<u64> {
        if let Some(v) = self.cache.get(&i) {
            return Ok(*v);
        }
        self.ctx.check_cancel()?;
        let o = step_options(self.o, &self.steps[i]);
        let noop = |_f: f32| {};
        let inner = Ctx::new(&noop, self.ctx.cancel_token(), self.ctx.scratch);
        let v = match &self.sample {
            Some((s, slen)) => {
                let out = self.ctx.scratch.join(format!("pred{i}.gif"));
                compress(s, &out, &o, &inner)?;
                let r = crate::file_len(&out)? as f64 / (*slen).max(1) as f64;
                let _ = std::fs::remove_file(&out);
                (self.size as f64 * r).round() as u64
            }
            None => {
                let out = self.real_path(i);
                compress(self.input, &out, &o, &inner)?;
                crate::file_len(&out)?
            }
        };
        self.cache.insert(i, v);
        Ok(v)
    }
}

impl Predictor<'_> {
    /// First step in `lo..=hi` whose prediction (times `corr`) is at most `limit`; `None` if even `hi` is above it.
    fn first_fit(&mut self, lo: usize, hi: usize, corr: f64, limit: f64) -> Result<Option<usize>> {
        if lo > hi || self.predict(hi)? as f64 * corr > limit {
            return Ok(None);
        }
        let (mut lo, mut hi) = (lo, hi);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.predict(mid)? as f64 * corr <= limit {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        Ok(Some(lo))
    }
}

/// Whole-file runs allowed for one fit-to-size job.
const MAX_FULL_RUNS: usize = 3;
/// A result below this share of the target is worth another, lighter try.
const GOOD_ENOUGH: f64 = 0.9;

/// Compress to at most `target` bytes: find the lightest ladder step predicted to fit (bisecting on a sample for
/// big GIFs), run it for real, then use the real/predicted ratio to correct the remaining predictions: go stronger
/// when it is still too big, or try a lighter step when it landed well under the target (at most
/// `MAX_FULL_RUNS` whole-file runs). When even the strongest step is too big the smallest result is written and a
/// note says so.
pub fn compress_fit(input: &Path, output: &Path, o: &Options, target: u64, ctx: &Ctx) -> Result<Option<String>> {
    let size = crate::file_len(input)?;
    ctx.progress(0.02);
    if size <= target {
        compress(input, output, o, ctx)?;
        if crate::file_len(output)? >= size {
            std::fs::copy(input, output)?;
        }
        return Ok(None);
    }
    let steps = ladder(tools::find("ffmpeg").is_some());
    let last = steps.len() - 1;
    let sample = make_sample(input, size, ctx)?.map(|s| crate::file_len(&s).map(|l| (s, l))).transpose()?;
    let mut pr = Predictor { input, size, sample, o, steps: &steps, ctx, cache: HashMap::new() };
    let t = target as f64;
    // a sample is only an estimate: aim a little under the target
    let allowed = if pr.sampled() { t * 0.95 } else { t };
    ctx.progress(0.1);
    let mut idx = pr.first_fit(0, last, 1.0, allowed)?.unwrap_or(last);
    ctx.progress(0.35);
    let best = ctx.scratch.join("best.gif");
    let mut best_len = u64::MAX;
    let mut fit_idx: Option<usize> = None; // lightest step that really fit
    let mut bad_idx: Option<usize> = None; // strongest step that really did not fit
    let mut runs = 0;
    loop {
        ctx.check_cancel()?;
        let real = if pr.sampled() {
            let out = pr.real_path(idx);
            let noop = |_f: f32| {};
            let inner = Ctx::new(&noop, ctx.cancel_token(), ctx.scratch);
            compress(input, &out, &step_options(o, &steps[idx]), &inner)?;
            out
        } else {
            pr.predict(idx)?;
            pr.real_path(idx)
        };
        runs += 1;
        let len = crate::file_len(&real)?;
        let fits = len <= target;
        // keep the lightest result that fits; without one, the smallest
        let better = if fits { fit_idx.is_none_or(|f| idx < f) } else { fit_idx.is_none() && len < best_len };
        if better {
            best_len = len;
            std::fs::copy(&real, &best)?;
        }
        let _ = std::fs::remove_file(&real);
        if fits {
            fit_idx = Some(fit_idx.map_or(idx, |f| f.min(idx)));
        } else {
            bad_idx = Some(bad_idx.map_or(idx, |b| b.max(idx)));
        }
        ctx.progress(0.35 + 0.6 * runs as f32 / MAX_FULL_RUNS as f32);
        if runs >= MAX_FULL_RUNS {
            break;
        }
        // The prediction was off by this factor; apply it to the other steps.
        let corr = len as f64 / pr.predict(idx)?.max(1) as f64;
        let next = match fit_idx {
            Some(f) if (best_len as f64) >= t * GOOD_ENOUGH => {
                let _ = f;
                break;
            }
            Some(f) => {
                // landed well under the target: a lighter step may still fit
                let lo = bad_idx.map_or(0, |b| b + 1);
                if f == 0 || lo >= f {
                    break;
                }
                match pr.first_fit(lo, f - 1, corr, t * 0.98)? {
                    Some(j) => j,
                    None => break,
                }
            }
            None => {
                if idx == last {
                    break;
                }
                pr.first_fit(idx + 1, last, corr, allowed)?.unwrap_or(last)
            }
        };
        idx = next;
    }
    std::fs::copy(&best, output)?;
    Ok((best_len > target).then(|| format!("Could not get under {}; smallest was {}", mb(target), mb(best_len))))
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
    fn ladder_gets_stronger() {
        let l = ladder(true);
        assert_eq!(l[0], Step { lossy: 0, colors: 256, scale: 100, keep_every: 1 });
        assert_eq!(l.last().unwrap().keep_every, 2);
        assert_eq!(ladder(false).last().unwrap().keep_every, 1);
        assert_eq!(l.len(), ladder(false).len() + 1);
        for w in l.windows(2) {
            let (a, b) = (w[0], w[1]);
            assert!(b.lossy >= a.lossy && b.colors <= a.colors && b.scale <= a.scale && b.keep_every >= a.keep_every);
            assert_ne!(a, b);
        }
    }

    #[test]
    fn step_options_override_level_values() {
        let o = step_options(
            &eff(0).merged(&Options::new().with("dither", "floyd")),
            ladder(true).iter().find(|s| s.colors == 64).unwrap(),
        );
        assert_eq!((o.i64_or("lossy", -1), o.i64_or("colors", -1), o.i64_or("scale", -1)), (200, 64, 100));
        assert_eq!(o.str("dither"), Some("floyd"));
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
