//! Light video tools on FFmpeg: clip (to GIF, MP4 or WebM), mute, extract audio, join, burn in subtitles,
//! speed change and rotate.
//!
//! Every operation builds its argument vector in a pure function (unit-tested without FFmpeg), then runs it
//! with progress and cancellation through [`run_ffmpeg_in`].

use crate::ffmpeg::{parse_time, run_ffmpeg_in};
use refract_core::{Ctx, Error, Options, Result, StepRequest, format, tools};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Target of [`clip`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipTarget {
    Gif,
    Mp4,
    Webm,
}

impl ClipTarget {
    pub fn ext(self) -> &'static str {
        match self {
            ClipTarget::Gif => "gif",
            ClipTarget::Mp4 => "mp4",
            ClipTarget::Webm => "webm",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "gif" => Some(Self::Gif),
            "mp4" => Some(Self::Mp4),
            "webm" => Some(Self::Webm),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClipOptions {
    /// Start / end as typed (`90`, `1:30`, `0:05.5`); empty = from the start / to the end.
    pub start: Option<String>,
    pub end: Option<String>,
    pub target: ClipTarget,
    /// GIF frame rate.
    pub fps: u32,
    /// Output width in pixels (never upscales); `None` keeps the source size. GIF defaults to 480 in callers.
    pub width: Option<u32>,
    /// MP4/MKV only: cut with `-c copy` (fast, but only at keyframes).
    pub fast: bool,
    /// GIF: loop forever (otherwise play once).
    pub looping: bool,
    /// GIF: run the result through gifsicle when it is installed.
    pub optimize: bool,
}

impl Default for ClipOptions {
    fn default() -> Self {
        Self {
            start: None,
            end: None,
            target: ClipTarget::Mp4,
            fps: 12,
            width: None,
            fast: false,
            looping: true,
            optimize: true,
        }
    }
}

pub(crate) fn os(items: &[&str]) -> Vec<OsString> {
    items.iter().map(OsString::from).collect()
}

pub(crate) fn secs(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub(crate) fn base_args() -> Vec<OsString> {
    os(&["-hide_banner", "-nostdin", "-v", "error", "-nostats", "-progress", "pipe:1", "-y"])
}

pub(crate) fn invalid(key: &str, msg: impl Into<String>) -> Error {
    Error::InvalidOption { key: key.into(), message: msg.into() }
}

/// Parse optional start/end into seconds and check their order.
pub fn parse_range(start: Option<&str>, end: Option<&str>) -> Result<(f64, Option<f64>)> {
    let get = |key: &str, v: Option<&str>| -> Result<Option<f64>> {
        match v.map(str::trim).filter(|s| !s.is_empty()) {
            None => Ok(None),
            Some(s) => {
                parse_time(s).map(Some).ok_or_else(|| invalid(key, format!("'{s}' is not a time (seconds or m:ss)")))
            }
        }
    };
    let s = get("start", start)?.unwrap_or(0.0);
    let e = get("end", end)?;
    if let Some(e) = e
        && e <= s
    {
        return Err(invalid("end", "the end must be after the start"));
    }
    Ok((s, e))
}

/// Scale filter that never upscales and keeps an even height. `None` when no width is wanted.
fn scale_filter(width: Option<u32>, lanczos: bool) -> Option<String> {
    let w = width.filter(|w| *w > 0)?;
    let flags = if lanczos { ":flags=lanczos" } else { "" };
    Some(format!("scale=w='min({w},iw)':h=-2{flags}"))
}

/// The input-side seek arguments: `-ss S [-t D]`.
fn seek_args(start: f64, duration: Option<f64>) -> Vec<OsString> {
    let mut a = Vec::new();
    if start > 0.0 {
        a.extend(os(&["-ss", &secs(start)]));
    }
    if let Some(d) = duration {
        a.extend(os(&["-t", &secs(d)]));
    }
    a
}

/// FFmpeg arguments for [`clip`].
pub fn clip_args(input: &Path, output: &Path, o: &ClipOptions, start: f64, end: Option<f64>) -> Result<Vec<OsString>> {
    if o.fast && o.target != ClipTarget::Mp4 {
        return Err(invalid("fast", "fast cuts (stream copy) are only available for MP4"));
    }
    let duration = end.map(|e| e - start);
    let mut a = base_args();
    a.extend(seek_args(start, duration));
    a.push("-i".into());
    a.push(input.as_os_str().to_owned());
    match o.target {
        ClipTarget::Gif => {
            let fps = o.fps.clamp(1, 60);
            let mut pre = format!("fps={fps}");
            if let Some(sc) = scale_filter(o.width, true) {
                pre.push(',');
                pre.push_str(&sc);
            }
            let graph = format!(
                "{pre},split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle"
            );
            a.extend(os(&["-an", "-sn", "-vf"]));
            a.push(graph.into());
            a.extend(os(&["-loop", if o.looping { "0" } else { "-1" }]));
        }
        ClipTarget::Mp4 if o.fast => {
            a.extend(os(&["-map", "0:v:0", "-map", "0:a:0?", "-c", "copy", "-avoid_negative_ts", "make_zero"]));
            a.extend(os(&["-movflags", "+faststart"]));
        }
        ClipTarget::Mp4 => {
            a.extend(os(&["-map", "0:v:0", "-map", "0:a:0?", "-sn"]));
            if let Some(sc) = scale_filter(o.width, false) {
                a.extend(os(&["-vf", &sc]));
            }
            a.extend(os(&["-c:v", "libx264", "-preset", "medium", "-crf", "20", "-pix_fmt", "yuv420p"]));
            a.extend(os(&["-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart"]));
        }
        ClipTarget::Webm => {
            a.extend(os(&["-map", "0:v:0", "-map", "0:a:0?", "-sn"]));
            if let Some(sc) = scale_filter(o.width, false) {
                a.extend(os(&["-vf", &sc]));
            }
            a.extend(os(&["-c:v", "libvpx-vp9", "-crf", "32", "-b:v", "0", "-row-mt", "1", "-pix_fmt", "yuv420p"]));
            a.extend(os(&["-c:a", "libopus", "-b:a", "128k"]));
        }
    }
    a.push(output.as_os_str().to_owned());
    Ok(a)
}

/// Seconds of media in a file, via ffprobe.
fn duration_of(input: &Path, ctx: &Ctx) -> Option<f64> {
    crate::probe_duration(input, ctx)
}

fn absolute(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

pub(crate) fn ffmpeg() -> Result<PathBuf> {
    crate::tool_path("ffmpeg")
}

pub(crate) fn check_input(input: &Path) -> Result<()> {
    if input.is_file() { Ok(()) } else { Err(Error::other(format!("{}: no such file", input.display()))) }
}

/// Cut a clip out of a video: GIF, MP4 or WebM. GIFs go through gifsicle afterwards when `optimize` is set and
/// gifsicle is installed.
pub fn clip(input: &Path, output: &Path, o: &ClipOptions, ctx: &Ctx) -> Result<()> {
    check_input(input)?;
    let exe = ffmpeg()?;
    let (start, end) = parse_range(o.start.as_deref(), o.end.as_deref())?;
    let total = duration_of(input, ctx);
    let len = match (end, total) {
        (Some(e), Some(t)) => Some(e.min(t) - start),
        (Some(e), None) => Some(e - start),
        (None, Some(t)) => Some(t - start),
        (None, None) => None,
    };
    if let Some(l) = len
        && l <= 0.0
    {
        return Err(invalid("start", "the start is past the end of the video"));
    }
    let args = clip_args(input, output, o, start, end)?;
    ctx.check_cancel()?;
    let gif_opt = o.target == ClipTarget::Gif && o.optimize && tools::find("gifsicle").is_some();
    let top = if gif_opt { 0.9 } else { 1.0 };
    let scaled = |f: f32| ctx.progress(f * top);
    let sub = Ctx::new(&scaled, ctx.cancel_token(), ctx.scratch);
    run_ffmpeg_in(&exe, &args, &sub, len, None)?;
    if gif_opt {
        ctx.check_cancel()?;
        optimize_gif(output, ctx);
    }
    ctx.progress(1.0);
    Ok(())
}

/// gifsicle -O3 with light lossy compression; keeps the original when the result is not smaller.
fn optimize_gif(gif: &Path, ctx: &Ctx) {
    let Some(exe) = tools::find("gifsicle") else { return };
    let tmp = ctx.scratch.join("optimized.gif");
    let mut cmd = tools::command(&exe);
    cmd.args(["--no-warnings", "-O3", "--lossy=30"]).arg(gif).arg("-o").arg(&tmp);
    if tools::run("gifsicle", cmd, ctx.cancel_token()).is_err() {
        return;
    }
    let (a, b) = (std::fs::metadata(gif).map(|m| m.len()), std::fs::metadata(&tmp).map(|m| m.len()));
    if let (Ok(a), Ok(b)) = (a, b)
        && b > 0
        && b < a
    {
        let _ = crate::move_file(&tmp, gif);
    }
}

// ───────────────────────────── mute / audio / speed / rotate ─────────────────────────────

/// `-an -c:v copy`: the same video without its audio.
pub fn mute_args(input: &Path, output: &Path) -> Vec<OsString> {
    let mut a = base_args();
    a.push("-i".into());
    a.push(input.as_os_str().to_owned());
    a.extend(os(&["-map", "0:v", "-map", "0:s?", "-c", "copy", "-an"]));
    a.push(output.as_os_str().to_owned());
    a
}

pub fn mute(input: &Path, output: &Path, ctx: &Ctx) -> Result<()> {
    check_input(input)?;
    let exe = ffmpeg()?;
    run_ffmpeg_in(&exe, &mute_args(input, output), ctx, duration_of(input, ctx), None)
}

/// Audio formats [`extract_audio`] writes.
pub const AUDIO_FORMATS: &[&str] = &["mp3", "m4a", "wav", "flac", "opus"];

/// Codec arguments for an audio file extension.
pub fn audio_codec_args(ext: &str) -> Result<Vec<OsString>> {
    Ok(match ext.to_ascii_lowercase().as_str() {
        "mp3" => os(&["-c:a", "libmp3lame", "-q:a", "2"]),
        "m4a" | "aac" => os(&["-c:a", "aac", "-b:a", "192k"]),
        "wav" => os(&["-c:a", "pcm_s16le"]),
        "flac" => os(&["-c:a", "flac"]),
        "opus" => os(&["-c:a", "libopus", "-b:a", "128k"]),
        other => {
            return Err(Error::Unsupported(format!(
                "cannot extract audio as '{other}' (use mp3, m4a, wav, flac, opus)"
            )));
        }
    })
}

pub fn audio_args(input: &Path, output: &Path) -> Result<Vec<OsString>> {
    let ext = output.extension().and_then(|e| e.to_str()).unwrap_or("");
    let mut a = base_args();
    a.push("-i".into());
    a.push(input.as_os_str().to_owned());
    a.extend(os(&["-map", "0:a:0", "-vn", "-sn"]));
    a.extend(audio_codec_args(ext)?);
    a.push(output.as_os_str().to_owned());
    Ok(a)
}

/// Extract the audio track; the format follows the output's extension.
pub fn extract_audio(input: &Path, output: &Path, ctx: &Ctx) -> Result<()> {
    check_input(input)?;
    let args = audio_args(input, output)?;
    run_ffmpeg_in(&ffmpeg()?, &args, ctx, duration_of(input, ctx), None)
}

/// `atempo` chain for a speed factor (each stage must be within 0.5..=2).
pub fn atempo_chain(factor: f64) -> String {
    let mut f = factor;
    let mut parts = Vec::new();
    while f > 2.0 + 1e-9 {
        parts.push("atempo=2.0".to_string());
        f /= 2.0;
    }
    while f < 0.5 - 1e-9 {
        parts.push("atempo=0.5".to_string());
        f /= 0.5;
    }
    parts.push(format!("atempo={}", secs(f)));
    parts.join(",")
}

pub fn speed_args(input: &Path, output: &Path, factor: f64, has_audio: bool) -> Result<Vec<OsString>> {
    if !(0.25..=16.0).contains(&factor) || !factor.is_finite() {
        return Err(invalid("factor", "the speed factor must be between 0.25 and 16"));
    }
    let mut a = base_args();
    a.push("-i".into());
    a.push(input.as_os_str().to_owned());
    a.extend(os(&["-map", "0:v:0", "-vf"]));
    a.push(format!("setpts=PTS/{}", secs(factor)).into());
    if has_audio {
        a.extend(os(&["-map", "0:a:0", "-af"]));
        a.push(atempo_chain(factor).into());
        a.extend(os(&["-c:a", "aac", "-b:a", "160k"]));
    } else {
        a.push("-an".into());
    }
    a.extend(os(&["-c:v", "libx264", "-preset", "medium", "-crf", "20", "-pix_fmt", "yuv420p"]));
    a.extend(os(&["-movflags", "+faststart"]));
    a.push(output.as_os_str().to_owned());
    Ok(a)
}

/// Change the playback speed (audio pitch is preserved).
pub fn speed(input: &Path, output: &Path, factor: f64, ctx: &Ctx) -> Result<()> {
    check_input(input)?;
    let probe = probe(input, ctx.cancel_token())?;
    let args = speed_args(input, output, factor, probe.audio.is_some())?;
    run_ffmpeg_in(&ffmpeg()?, &args, ctx, Some(probe.duration / factor), None)
}

/// `transpose` filter for a clockwise rotation of 90, 180 or 270 degrees.
pub fn rotate_filter(degrees: i32) -> Result<&'static str> {
    match degrees.rem_euclid(360) {
        90 => Ok("transpose=1"),
        180 => Ok("transpose=1,transpose=1"),
        270 => Ok("transpose=2"),
        _ => Err(invalid("angle", "the angle must be 90, 180 or 270")),
    }
}

pub fn rotate_args(input: &Path, output: &Path, degrees: i32) -> Result<Vec<OsString>> {
    let mut a = base_args();
    a.push("-i".into());
    a.push(input.as_os_str().to_owned());
    a.extend(os(&["-map", "0:v:0", "-map", "0:a:0?", "-vf", rotate_filter(degrees)?]));
    a.extend(os(&["-c:v", "libx264", "-preset", "medium", "-crf", "18", "-pix_fmt", "yuv420p", "-c:a", "copy"]));
    a.extend(os(&["-metadata:s:v", "rotate=0", "-movflags", "+faststart"]));
    a.push(output.as_os_str().to_owned());
    Ok(a)
}

/// Rotate the picture clockwise by 90, 180 or 270 degrees.
pub fn rotate(input: &Path, output: &Path, degrees: i32, ctx: &Ctx) -> Result<()> {
    check_input(input)?;
    let args = rotate_args(input, output, degrees)?;
    run_ffmpeg_in(&ffmpeg()?, &args, ctx, duration_of(input, ctx), None)
}

// ───────────────────────────── subtitles ─────────────────────────────

#[derive(Debug, Clone)]
pub struct SubsOptions {
    /// libass font size (script units: 24 is about 8% of the picture height).
    pub font_size: u32,
    /// Distance from the bottom edge, in the same units.
    pub margin: u32,
}

impl Default for SubsOptions {
    fn default() -> Self {
        Self { font_size: 24, margin: 20 }
    }
}

/// Where the subtitle text comes from.
#[derive(Debug, Clone)]
pub enum SubsSource {
    /// An existing `.srt` / `.vtt` / `.ass` file.
    File(PathBuf),
    /// Transcribe the video's speech with Whisper first.
    Whisper { model: String, language: String },
}

/// `subtitles=<file>:force_style='...'`. `file` must be a plain relative name (no `:` or `\`), see [`burn_subs`].
pub fn subtitles_filter(file: &str, o: &SubsOptions) -> String {
    format!(
        "subtitles=filename={file}:force_style='FontSize={},MarginV={},Outline=2,Shadow=0'",
        o.font_size.clamp(6, 120),
        o.margin.clamp(0, 200)
    )
}

pub fn subs_args(input: &Path, output: &Path, file: &str, o: &SubsOptions) -> Vec<OsString> {
    let mut a = base_args();
    a.push("-i".into());
    a.push(input.as_os_str().to_owned());
    a.extend(os(&["-map", "0:v:0", "-map", "0:a:0?", "-sn", "-vf"]));
    a.push(subtitles_filter(file, o).into());
    a.extend(os(&["-c:v", "libx264", "-preset", "medium", "-crf", "20", "-pix_fmt", "yuv420p", "-c:a", "copy"]));
    a.extend(os(&["-movflags", "+faststart"]));
    a.push(output.as_os_str().to_owned());
    a
}

/// Make an SRT from a video's speech with the Whisper backend. Progress occupies `0..=1` of `ctx`.
pub fn transcribe(input: &Path, srt: &Path, model: &str, language: &str, ctx: &Ctx) -> Result<()> {
    use refract_core::Backend;
    let from = format::from_path(input).ok_or_else(|| Error::UndetectedFormat(input.to_path_buf()))?;
    let to = format::get("srt").ok_or_else(|| Error::UnknownFormat("srt".into()))?;
    let options = Options::new().with("model", model).with("language", language);
    let sub_scratch = ctx.scratch.join("whisper");
    std::fs::create_dir_all(&sub_scratch)?;
    let forward = |f: f32| ctx.progress(f);
    let sub = Ctx::new(&forward, ctx.cancel_token(), &sub_scratch);
    let req = StepRequest { input, output: srt, from, to, options: &options };
    crate::whisper::Whisper.convert(&req, &sub)?;
    let _ = std::fs::remove_dir_all(&sub_scratch);
    Ok(())
}

/// Burn subtitles into the picture. The subtitle file is copied to the scratch folder under a simple name and
/// FFmpeg runs there, which sidesteps the filtergraph escaping of Windows paths (`C:\...`).
pub fn burn_subs(input: &Path, source: &SubsSource, output: &Path, o: &SubsOptions, ctx: &Ctx) -> Result<()> {
    check_input(input)?;
    let exe = ffmpeg()?;
    // FFmpeg runs in another folder, so relative paths must be made absolute first.
    let (input, output) = (&absolute(input), &absolute(output));
    let dir = ctx.scratch.join("subs");
    std::fs::create_dir_all(&dir)?;
    let (name, part) = match source {
        SubsSource::File(p) => {
            if !p.is_file() {
                return Err(Error::other(format!("{}: no such subtitle file", p.display())));
            }
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("srt").to_ascii_lowercase();
            if !["srt", "vtt", "ass", "ssa"].contains(&ext.as_str()) {
                return Err(Error::Unsupported(format!(
                    "'.{ext}' subtitles are not supported (use .srt, .vtt or .ass)"
                )));
            }
            let name = format!("subs.{ext}");
            std::fs::copy(p, dir.join(&name))?;
            (name, (0.0, 0.0))
        }
        SubsSource::Whisper { model, language } => {
            let scaled = |f: f32| ctx.progress(f * 0.6);
            let sub = Ctx::new(&scaled, ctx.cancel_token(), ctx.scratch);
            let srt = dir.join("subs.srt");
            transcribe(input, &srt, model, language, &sub)?;
            if std::fs::read_to_string(&srt).map(|t| t.trim().is_empty()).unwrap_or(true) {
                return Err(Error::Unsupported("Whisper found no speech, so there are no subtitles to burn in".into()));
            }
            ("subs.srt".to_string(), (0.6, 1.0))
        }
    };
    ctx.check_cancel()?;
    let (from, to) = if part.1 > 0.0 { part } else { (0.0, 1.0) };
    let mapped = move |f: f32| ctx.progress(from + (to - from) * f);
    let sub = Ctx::new(&mapped, ctx.cancel_token(), ctx.scratch);
    let args = subs_args(input, output, &name, o);
    run_ffmpeg_in(&exe, &args, &sub, duration_of(input, ctx), Some(&dir))?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

// ───────────────────────────── join ─────────────────────────────

/// What FFmpeg reports about a media file.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaInfo {
    pub duration: f64,
    pub vcodec: String,
    pub width: u32,
    pub height: u32,
    pub fps: String,
    pub pix_fmt: String,
    /// `(codec, sample rate, channels)` of the first audio stream.
    pub audio: Option<(String, String, u32)>,
}

/// Parse `ffprobe -of json` output.
pub fn parse_probe(json: &str) -> Option<MediaInfo> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let streams = v.get("streams")?.as_array()?;
    let text = |s: &serde_json::Value, k: &str| s.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let v0 = streams.iter().find(|s| s.get("codec_type").and_then(|t| t.as_str()) == Some("video"))?;
    let a0 = streams.iter().find(|s| s.get("codec_type").and_then(|t| t.as_str()) == Some("audio"));
    let duration = v.get("format")?.get("duration")?.as_str()?.parse::<f64>().ok()?;
    Some(MediaInfo {
        duration,
        vcodec: text(v0, "codec_name"),
        width: v0.get("width")?.as_u64()? as u32,
        height: v0.get("height")?.as_u64()? as u32,
        fps: text(v0, "r_frame_rate"),
        pix_fmt: text(v0, "pix_fmt"),
        audio: a0.map(|a| {
            (
                text(a, "codec_name"),
                text(a, "sample_rate"),
                a.get("channels").and_then(|c| c.as_u64()).unwrap_or(2) as u32,
            )
        }),
    })
}

/// Probe streams and duration with ffprobe.
pub fn probe(input: &Path, cancel: &refract_core::CancelToken) -> Result<MediaInfo> {
    let exe = tools::find("ffprobe")
        .ok_or_else(|| Error::tool("FFprobe", format!("is not installed. {}", tools::install_hint("ffprobe"))))?;
    let mut cmd = tools::command(&exe);
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "stream=codec_type,codec_name,width,height,r_frame_rate,pix_fmt,sample_rate,channels:format=duration",
        "-of",
        "json",
    ])
    .arg(input);
    let out = tools::run("FFprobe", cmd, cancel)?;
    parse_probe(&String::from_utf8_lossy(&out.stdout))
        .ok_or_else(|| Error::Unsupported(format!("{}: not a video FFmpeg can read", input.display())))
}

/// Whether the streams of all files can be concatenated without re-encoding.
pub fn can_copy_join(infos: &[MediaInfo]) -> bool {
    let Some(first) = infos.first() else { return false };
    infos.iter().all(|i| {
        i.vcodec == first.vcodec
            && i.width == first.width
            && i.height == first.height
            && i.fps == first.fps
            && i.pix_fmt == first.pix_fmt
            && i.audio == first.audio
    })
}

/// Concat demuxer list file contents.
pub fn concat_list(files: &[PathBuf]) -> String {
    files
        .iter()
        .map(|f| {
            let p = f.to_string_lossy().replace('\\', "/").replace('\'', "'\\''");
            format!("file '{p}'\n")
        })
        .collect()
}

pub fn join_copy_args(list: &Path, output: &Path) -> Vec<OsString> {
    let mut a = base_args();
    a.extend(os(&["-f", "concat", "-safe", "0", "-i"]));
    a.push(list.as_os_str().to_owned());
    a.extend(os(&["-map", "0:v:0", "-map", "0:a:0?", "-c", "copy", "-movflags", "+faststart"]));
    a.push(output.as_os_str().to_owned());
    a
}

/// Filter graph that scales/pads every input to `w`x`h` at 30 fps and concatenates picture and sound.
pub fn join_filter(infos: &[MediaInfo], w: u32, h: u32) -> String {
    let with_audio = infos.iter().any(|i| i.audio.is_some());
    let mut parts = Vec::new();
    let mut labels = String::new();
    for (n, i) in infos.iter().enumerate() {
        parts.push(format!(
            "[{n}:v:0]scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=30,format=yuv420p[v{n}]"
        ));
        labels.push_str(&format!("[v{n}]"));
        if with_audio {
            if i.audio.is_some() {
                parts.push(format!(
                    "[{n}:a:0]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo,atrim=duration={},asetpts=PTS-STARTPTS[a{n}]",
                    secs(i.duration)
                ));
            } else {
                parts.push(format!(
                    "anullsrc=r=48000:cl=stereo,atrim=duration={},asetpts=PTS-STARTPTS[a{n}]",
                    secs(i.duration)
                ));
            }
            labels.push_str(&format!("[a{n}]"));
        }
    }
    parts.push(format!(
        "{labels}concat=n={}:v=1:a={}[v]{}",
        infos.len(),
        u8::from(with_audio),
        if with_audio { "[a]" } else { "" }
    ));
    parts.join(";")
}

pub fn join_reencode_args(files: &[PathBuf], infos: &[MediaInfo], output: &Path) -> Vec<OsString> {
    let first = &infos[0];
    // Even dimensions for H.264.
    let (w, h) = (first.width & !1, first.height & !1);
    let mut a = base_args();
    for f in files {
        a.push("-i".into());
        a.push(f.as_os_str().to_owned());
    }
    a.push("-filter_complex".into());
    a.push(join_filter(infos, w.max(2), h.max(2)).into());
    a.extend(os(&["-map", "[v]"]));
    if infos.iter().any(|i| i.audio.is_some()) {
        a.extend(os(&["-map", "[a]", "-c:a", "aac", "-b:a", "192k"]));
    }
    a.extend(os(&["-c:v", "libx264", "-preset", "medium", "-crf", "20", "-pix_fmt", "yuv420p", "-r", "30"]));
    a.extend(os(&["-movflags", "+faststart"]));
    a.push(output.as_os_str().to_owned());
    a
}

/// How [`join`] combined the files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinMode {
    /// Same codec and size: streams copied, no quality loss.
    Copied,
    /// Different formats: re-encoded to H.264/AAC at the first video's size, 30 fps.
    Reencoded,
}

/// Join videos in the order given.
pub fn join(inputs: &[PathBuf], output: &Path, ctx: &Ctx) -> Result<JoinMode> {
    if inputs.len() < 2 {
        return Err(Error::other("joining needs at least two videos"));
    }
    for i in inputs {
        check_input(i)?;
    }
    let exe = ffmpeg()?;
    // The concat list is read relative to its own folder, so use absolute paths.
    let inputs: &[PathBuf] = &inputs.iter().map(|p| absolute(p)).collect::<Vec<_>>();
    let mut infos = Vec::new();
    for i in inputs {
        ctx.check_cancel()?;
        infos.push(probe(i, ctx.cancel_token())?);
    }
    let total: f64 = infos.iter().map(|i| i.duration).sum();
    if can_copy_join(&infos) {
        let list = ctx.scratch.join("concat.txt");
        std::fs::write(&list, concat_list(inputs))?;
        run_ffmpeg_in(&exe, &join_copy_args(&list, output), ctx, Some(total), None)?;
        Ok(JoinMode::Copied)
    } else {
        run_ffmpeg_in(&exe, &join_reencode_args(inputs, &infos, output), ctx, Some(total), None)?;
        Ok(JoinMode::Reencoded)
    }
}

/// Pixel size of the first picture/video stream (images too), or `None` without ffprobe or when unknown.
pub fn media_dimensions(path: &Path) -> Option<(u32, u32)> {
    let exe = tools::find("ffprobe")?;
    let mut cmd = tools::command(&exe);
    cmd.args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0:s=x"])
        .arg(path);
    let out = tools::run("FFprobe", cmd, &refract_core::CancelToken::new()).ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (w, h) = text.lines().next()?.trim().split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

/// Container extension for an H.264 re-encode of `input`: its own when it can hold H.264 (mp4, mkv, mov), else mp4.
pub fn h264_ext(input: &Path) -> String {
    match input.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase) {
        Some(e) if ["mp4", "mkv", "mov", "m4v"].contains(&e.as_str()) => e,
        _ => "mp4".to_string(),
    }
}

/// `<stem><suffix>.<ext>` file name for a derived output.
pub fn derived_name(input: &Path, suffix: &str, ext: &str) -> String {
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "video".into());
    format!("{stem}{suffix}.{ext}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strs(a: Vec<OsString>) -> Vec<String> {
        a.into_iter().map(|x| x.to_string_lossy().into_owned()).collect()
    }
    fn has(a: &[String], seq: &[&str]) -> bool {
        a.windows(seq.len()).any(|w| w.iter().zip(seq).all(|(x, y)| x == y))
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range(Some("0:05"), Some("0:12")).unwrap(), (5.0, Some(12.0)));
        assert_eq!(parse_range(None, Some("")).unwrap(), (0.0, None));
        assert_eq!(parse_range(Some("1:02:03.5"), None).unwrap(), (3723.5, None));
        assert!(parse_range(Some("10"), Some("5")).is_err());
        assert!(parse_range(Some("x"), None).is_err());
    }

    #[test]
    fn gif_clip_command() {
        let o = ClipOptions { target: ClipTarget::Gif, width: Some(480), ..Default::default() };
        let a = strs(clip_args(Path::new("in.mp4"), Path::new("o.gif"), &o, 5.0, Some(12.0)).unwrap());
        assert!(has(&a, &["-ss", "5", "-t", "7", "-i", "in.mp4"]));
        let vf = &a[a.iter().position(|x| x == "-vf").unwrap() + 1];
        assert!(vf.starts_with("fps=12,scale=w='min(480,iw)':h=-2:flags=lanczos,split"));
        assert!(vf.contains("palettegen") && vf.contains("paletteuse"));
        assert!(has(&a, &["-loop", "0"]) && a.contains(&"-an".to_string()));
        let o = ClipOptions { target: ClipTarget::Gif, looping: false, ..Default::default() };
        assert!(has(&strs(clip_args(Path::new("i"), Path::new("o.gif"), &o, 0.0, None).unwrap()), &["-loop", "-1"]));
    }

    #[test]
    fn video_clip_commands() {
        let mut o = ClipOptions::default();
        let a = strs(clip_args(Path::new("in.mkv"), Path::new("o.mp4"), &o, 0.0, Some(3.5)).unwrap());
        assert!(!a.contains(&"-ss".to_string()) && has(&a, &["-t", "3.5"]));
        assert!(has(&a, &["-c:v", "libx264"]) && has(&a, &["-c:a", "aac"]));
        o.fast = true;
        let a = strs(clip_args(Path::new("in.mp4"), Path::new("o.mp4"), &o, 1.0, None).unwrap());
        assert!(has(&a, &["-c", "copy"]) && !a.contains(&"libx264".to_string()));
        o.target = ClipTarget::Webm;
        assert!(clip_args(Path::new("i"), Path::new("o.webm"), &o, 0.0, None).is_err());
        o.fast = false;
        o.width = Some(640);
        let a = strs(clip_args(Path::new("i"), Path::new("o.webm"), &o, 0.0, None).unwrap());
        assert!(has(&a, &["-c:v", "libvpx-vp9"]) && a.iter().any(|x| x.contains("min(640,iw)")));
    }

    #[test]
    fn mute_audio_and_codecs() {
        let a = strs(mute_args(Path::new("a.mp4"), Path::new("b.mp4")));
        assert!(a.contains(&"-an".to_string()) && has(&a, &["-c", "copy"]));
        let a = strs(audio_args(Path::new("a.mp4"), Path::new("b.mp3")).unwrap());
        assert!(has(&a, &["-c:a", "libmp3lame"]) && a.contains(&"-vn".to_string()));
        assert!(audio_args(Path::new("a.mp4"), Path::new("b.xyz")).is_err());
    }

    #[test]
    fn speed_filters() {
        assert_eq!(atempo_chain(2.0), "atempo=2");
        assert_eq!(atempo_chain(4.0), "atempo=2.0,atempo=2");
        assert_eq!(atempo_chain(0.25), "atempo=0.5,atempo=0.5");
        assert_eq!(atempo_chain(1.5), "atempo=1.5");
        let a = strs(speed_args(Path::new("a.mp4"), Path::new("b.mp4"), 2.0, true).unwrap());
        assert!(has(&a, &["-vf", "setpts=PTS/2"]) && has(&a, &["-af", "atempo=2"]));
        let a = strs(speed_args(Path::new("a.mp4"), Path::new("b.mp4"), 0.5, false).unwrap());
        assert!(a.contains(&"-an".to_string()) && a.contains(&"setpts=PTS/0.5".to_string()));
        assert!(speed_args(Path::new("a"), Path::new("b"), 0.0, true).is_err());
        assert!(speed_args(Path::new("a"), Path::new("b"), 100.0, true).is_err());
    }

    #[test]
    fn rotation() {
        assert_eq!(rotate_filter(90).unwrap(), "transpose=1");
        assert_eq!(rotate_filter(-90).unwrap(), "transpose=2");
        assert_eq!(rotate_filter(180).unwrap(), "transpose=1,transpose=1");
        assert!(rotate_filter(45).is_err());
    }

    #[test]
    fn subtitles_command_has_no_paths_in_filter() {
        let o = SubsOptions { font_size: 30, margin: 40 };
        let f = subtitles_filter("subs.srt", &o);
        assert_eq!(f, "subtitles=filename=subs.srt:force_style='FontSize=30,MarginV=40,Outline=2,Shadow=0'");
        let a = strs(subs_args(Path::new("C:/v/in.mp4"), Path::new("C:/v/out.mp4"), "subs.srt", &o));
        let vf = &a[a.iter().position(|x| x == "-vf").unwrap() + 1];
        assert!(!vf.contains("C:") && vf.contains("FontSize=30"));
    }

    fn info(w: u32, audio: bool) -> MediaInfo {
        MediaInfo {
            duration: 3.0,
            vcodec: "h264".into(),
            width: w,
            height: 360,
            fps: "30/1".into(),
            pix_fmt: "yuv420p".into(),
            audio: audio.then(|| ("aac".into(), "44100".into(), 2)),
        }
    }

    #[test]
    fn probe_parsing_and_join_decision() {
        let json = r#"{"streams":[{"codec_name":"h264","codec_type":"video","width":640,"height":360,"pix_fmt":"yuv420p","r_frame_rate":"25/1"},
            {"codec_name":"aac","codec_type":"audio","sample_rate":"44100","channels":2}],"format":{"duration":"3.000000"}}"#;
        let i = parse_probe(json).unwrap();
        assert_eq!((i.width, i.height, i.duration), (640, 360, 3.0));
        assert_eq!(i.audio.unwrap().0, "aac");
        assert!(parse_probe(r#"{"streams":[],"format":{}}"#).is_none());
        assert!(can_copy_join(&[info(640, true), info(640, true)]));
        assert!(!can_copy_join(&[info(640, true), info(320, true)]));
        assert!(!can_copy_join(&[info(640, true), info(640, false)]));
    }

    #[test]
    fn join_commands() {
        let list = concat_list(&[PathBuf::from("C:\\v\\a b.mp4"), PathBuf::from("it's.mp4")]);
        assert_eq!(list, "file 'C:/v/a b.mp4'\nfile 'it'\\''s.mp4'\n");
        let infos = [info(640, true), info(320, false)];
        let f = join_filter(&infos, 640, 360);
        assert!(f.contains("scale=640:360:force_original_aspect_ratio=decrease,pad=640:360"));
        assert!(f.contains("anullsrc") && f.ends_with("concat=n=2:v=1:a=1[v][a]"));
        let f = join_filter(&[info(10, false), info(10, false)], 10, 10);
        assert!(f.ends_with("concat=n=2:v=1:a=0[v]") && !f.contains("anullsrc"));
        let a = strs(join_reencode_args(&[PathBuf::from("a.mp4"), PathBuf::from("b.mp4")], &infos, Path::new("o.mp4")));
        assert_eq!(a.iter().filter(|x| *x == "-i").count(), 2);
        assert!(has(&a, &["-map", "[a]"]) && has(&a, &["-r", "30"]));
    }

    #[test]
    fn names() {
        assert_eq!(derived_name(Path::new("C:/x/holiday.mov"), "-clip", "gif"), "holiday-clip.gif");
        assert_eq!(ClipTarget::parse("WebM"), Some(ClipTarget::Webm));
        assert_eq!(ClipTarget::parse("avi"), None);
        assert_eq!(h264_ext(Path::new("a.MKV")), "mkv");
        assert_eq!(h264_ext(Path::new("a.webm")), "mp4");
    }
}
