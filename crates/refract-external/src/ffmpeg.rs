//! FFmpeg: audio, video, animated images and frame extraction.

use refract_core::{
    Availability, Backend, COST_EXTERNAL, Ctx, Edge, Error, Format, OptionSpec, Options, Result, StepRequest, tools,
};
use std::collections::HashSet;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use crate::{opt_str, valid_rate};

pub struct Ffmpeg;

// ───────────────────────────── tables ─────────────────────────────

#[derive(Clone, Copy, PartialEq, Debug)]
enum VCodec {
    H264,
    Vp9,
    Mpeg4,
    Mpeg2,
    Wmv2,
    Theora,
    Raw,
}

impl VCodec {
    fn encoder(self) -> &'static str {
        match self {
            VCodec::H264 => "libx264",
            VCodec::Vp9 => "libvpx-vp9",
            VCodec::Mpeg4 => "mpeg4",
            VCodec::Mpeg2 => "mpeg2video",
            VCodec::Wmv2 => "wmv2",
            VCodec::Theora => "libtheora",
            VCodec::Raw => "rawvideo",
        }
    }
}

struct VideoTarget {
    id: &'static str,
    muxer: &'static str,
    v: VCodec,
    a: Option<&'static str>,
    /// Default audio sample rate (some codecs only support a few rates).
    ar: Option<u32>,
    extra: &'static [&'static str],
}

const fn vt(
    id: &'static str,
    muxer: &'static str,
    v: VCodec,
    a: Option<&'static str>,
    ar: Option<u32>,
    extra: &'static [&'static str],
) -> VideoTarget {
    VideoTarget { id, muxer, v, a, ar, extra }
}

static VIDEO_TARGETS: &[VideoTarget] = &[
    vt("mp4", "mp4", VCodec::H264, Some("aac"), None, &["-movflags", "+faststart"]),
    vt("m4v", "mp4", VCodec::H264, Some("aac"), None, &["-movflags", "+faststart"]),
    vt("mov", "mov", VCodec::H264, Some("aac"), None, &["-movflags", "+faststart"]),
    vt("mkv", "matroska", VCodec::H264, Some("aac"), None, &[]),
    vt("webm", "webm", VCodec::Vp9, Some("libopus"), None, &[]),
    vt("avi", "avi", VCodec::Mpeg4, Some("libmp3lame"), None, &["-vtag", "xvid"]),
    vt("wmv", "asf", VCodec::Wmv2, Some("wmav2"), None, &[]),
    vt("asf", "asf", VCodec::Wmv2, Some("wmav2"), None, &[]),
    vt("flv", "flv", VCodec::H264, Some("aac"), None, &[]),
    vt("f4v", "f4v", VCodec::H264, Some("aac"), None, &[]),
    vt("mpeg", "mpeg", VCodec::Mpeg2, Some("mp2"), Some(48000), &[]),
    vt("vob", "vob", VCodec::Mpeg2, Some("ac3"), Some(48000), &[]),
    vt("3gp", "3gp", VCodec::H264, Some("aac"), None, &[]),
    vt("3g2", "3g2", VCodec::H264, Some("aac"), None, &[]),
    vt("ts", "mpegts", VCodec::H264, Some("aac"), None, &[]),
    vt("ogv", "ogv", VCodec::Theora, Some("libvorbis"), None, &[]),
    vt("y4m", "yuv4mpegpipe", VCodec::Raw, None, None, &[]),
];

struct AudioTarget {
    id: &'static str,
    muxer: &'static str,
    codec: &'static str,
    ar: Option<u32>,
    /// Forced after user options (win over them).
    extra: &'static [&'static str],
}

const fn at(
    id: &'static str,
    muxer: &'static str,
    codec: &'static str,
    ar: Option<u32>,
    extra: &'static [&'static str],
) -> AudioTarget {
    AudioTarget { id, muxer, codec, ar, extra }
}

static AUDIO_TARGETS: &[AudioTarget] = &[
    at("mp3", "mp3", "libmp3lame", None, &[]),
    at("wav", "wav", "pcm_s16le", None, &[]),
    at("flac", "flac", "flac", None, &[]),
    at("ogg", "ogg", "libvorbis", None, &[]),
    at("opus", "opus", "libopus", None, &[]),
    at("aac", "adts", "aac", None, &[]),
    at("m4a", "ipod", "aac", None, &[]),
    at("m4r", "ipod", "aac", None, &[]),
    at("alac", "ipod", "alac", None, &[]),
    at("wma", "asf", "wmav2", None, &[]),
    at("aiff", "aiff", "pcm_s16be", None, &[]),
    at("ac3", "ac3", "ac3", Some(48000), &[]),
    at("eac3", "eac3", "eac3", Some(48000), &[]),
    at("dts", "dts", "dca", Some(48000), &["-strict", "-2"]),
    at("amr", "amr", "libopencore_amrnb", None, &["-ar", "8000", "-ac", "1"]),
    at("mka", "matroska", "flac", None, &[]),
    at("au", "au", "pcm_s16be", None, &[]),
    at("caf", "caf", "pcm_s16le", None, &[]),
    at("mp2", "mp2", "mp2", Some(48000), &[]),
    at("spx", "spx", "libspeex", None, &[]),
    at("w64", "w64", "pcm_s16le", None, &[]),
    at("voc", "voc", "pcm_s16le", None, &[]),
    at("wv", "wv", "wavpack", None, &[]),
];

static AUDIO_SOURCES: &[&str] = &[
    "mp3", "wav", "flac", "ogg", "opus", "aac", "m4a", "m4r", "alac", "wma", "aiff", "ac3", "eac3", "dts", "amr",
    "ape", "wv", "mka", "au", "caf", "mp2", "spx", "voc", "w64",
];

/// Containers with (usually) audio that can be demuxed and converted.
static VIDEO_SOURCES: &[&str] = &[
    "mp4", "mkv", "webm", "mov", "avi", "wmv", "flv", "f4v", "mpeg", "m4v", "3gp", "3g2", "ts", "ogv", "vob", "asf",
    "mxf", "rm", "swf", "dv", "y4m",
];

static ANIM: &[&str] = &["gif", "apng", "webp"];
static FRAME_TARGETS: &[&str] = &["jpg", "png"];

const PRESETS: &[&str] =
    &["ultrafast", "superfast", "veryfast", "faster", "fast", "medium", "slow", "slower", "veryslow"];

fn video_target(id: &str) -> Option<&'static VideoTarget> {
    VIDEO_TARGETS.iter().find(|t| t.id == id)
}
fn audio_target(id: &str) -> Option<&'static AudioTarget> {
    AUDIO_TARGETS.iter().find(|t| t.id == id)
}

// ───────────────────────── encoder detection ─────────────────────────

fn parse_encoders(text: &str) -> HashSet<String> {
    let mut set = HashSet::new();
    let mut in_list = false;
    for line in text.lines() {
        let t = line.trim();
        if !in_list {
            in_list = t.starts_with("------");
            continue;
        }
        let mut it = t.split_whitespace();
        if let (Some(flags), Some(name)) = (it.next(), it.next())
            && flags.len() == 6
        {
            set.insert(name.to_string());
        }
    }
    set
}

/// Encoders of the installed FFmpeg (cached after the first successful query).
fn encoders() -> Option<&'static HashSet<String>> {
    static E: OnceLock<HashSet<String>> = OnceLock::new();
    if let Some(e) = E.get() {
        return Some(e);
    }
    let path = tools::find("ffmpeg")?;
    let out = tools::command(&path).args(["-hide_banner", "-encoders"]).stdin(Stdio::null()).output().ok()?;
    let set = parse_encoders(&String::from_utf8_lossy(&out.stdout));
    if set.is_empty() {
        return None;
    }
    let _ = E.set(set);
    E.get()
}

/// Unknown (no ffmpeg) counts as available so the GUI can still show the edge.
pub fn has_encoder(name: &str) -> bool {
    encoders().map(|e| e.contains(name)).unwrap_or(true)
}

fn target_encoders_ok(to: &str) -> bool {
    if let Some(t) = audio_target(to) {
        return has_encoder(t.codec);
    }
    if let Some(t) = video_target(to) {
        return has_encoder(t.v.encoder()) && t.a.map(has_encoder).unwrap_or(true);
    }
    match to {
        "gif" => has_encoder("gif"),
        "apng" => has_encoder("apng"),
        "webp" => has_encoder("libwebp"),
        "jpg" => has_encoder("mjpeg"),
        "png" => has_encoder("png"),
        _ => false,
    }
}

// ───────────────────────────── helpers ─────────────────────────────

/// Parse `90`, `1.5`, `02:30`, `01:02:03.5` into seconds.
pub(crate) fn parse_time(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() || s.split(':').count() > 3 {
        return None;
    }
    let mut total = 0.0;
    for part in s.split(':') {
        let v: f64 = part.parse().ok()?;
        if !v.is_finite() || v < 0.0 {
            return None;
        }
        total = total * 60.0 + v;
    }
    Some(total)
}

fn time_opt(o: &Options, key: &str) -> Result<Option<(String, f64)>> {
    match opt_str(o, key) {
        None => Ok(None),
        Some(s) => match parse_time(s) {
            Some(v) => Ok(Some((s.to_string(), v))),
            None => Err(Error::InvalidOption {
                key: key.into(),
                message: format!("'{s}' is not a time (seconds or hh:mm:ss)"),
            }),
        },
    }
}

/// Start offset and length of the trimmed part, from `start` plus `duration` or `end`.
type Timed = Option<(String, f64)>;

fn trim_window(o: &Options) -> Result<(Timed, Timed)> {
    let start = time_opt(o, "start")?;
    let mut dur = time_opt(o, "duration")?;
    if dur.is_none()
        && let Some((_, end)) = time_opt(o, "end")?
    {
        let from = start.as_ref().map(|s| s.1).unwrap_or(0.0);
        if end <= from {
            return Err(Error::InvalidOption { key: "end".into(), message: "must be after the start time".into() });
        }
        let len = end - from;
        dur = Some((format!("{len:.3}"), len));
    }
    Ok((start, dur))
}

fn rate_opt(o: &Options, key: &'static str) -> Result<Option<String>> {
    match opt_str(o, key) {
        None => Ok(None),
        Some(s) if valid_rate(s) => Ok(Some(s.to_string())),
        Some(s) => Err(Error::InvalidOption { key: key.into(), message: format!("'{s}' is not a bitrate like 192k") }),
    }
}

fn clamp_q(o: &Options) -> i64 {
    o.i64_or("quality", 75).clamp(1, 100)
}

struct Args(Vec<OsString>);
impl Args {
    fn p(&mut self, s: impl Into<OsString>) -> &mut Self {
        self.0.push(s.into());
        self
    }
    fn many(&mut self, v: &[&str]) -> &mut Self {
        for s in v {
            self.0.push(OsString::from(*s));
        }
        self
    }
}

fn audio_default_bitrate(codec: &str) -> Option<&'static str> {
    Some(match codec {
        "libmp3lame" | "aac" | "wmav2" | "ac3" | "eac3" | "mp2" => "192k",
        "libopus" => "128k",
        "dca" => "768k",
        _ => return None,
    })
}

/// Scale filter for the user's width/height; `even` forces even dimensions when none are given.
fn scale_filter(w: i64, h: i64, even: bool) -> Option<String> {
    match (w > 0, h > 0) {
        (true, true) => Some(format!("scale={w}:{h}")),
        (true, false) => Some(format!("scale={w}:-2")),
        (false, true) => Some(format!("scale=-2:{h}")),
        (false, false) if even => Some("scale=trunc(iw/2)*2:trunc(ih/2)*2".to_string()),
        _ => None,
    }
}

/// Audio-related arguments shared by audio and video targets.
fn audio_opts(a: &mut Args, o: &Options, codec: &str, default_ar: Option<u32>) -> Result<()> {
    a.p("-c:a").p(codec);
    match rate_opt(o, "bitrate")? {
        Some(b) => {
            a.p("-b:a").p(b);
        }
        None => {
            if let Some(b) = audio_default_bitrate(codec) {
                a.p("-b:a").p(b);
            } else if codec == "libvorbis" {
                a.many(&["-q:a", "5"]);
            }
        }
    }
    let ar = o.i64_or("sample-rate", 0);
    if ar > 0 {
        a.p("-ar").p(ar.to_string());
    } else if let Some(d) = default_ar {
        a.p("-ar").p(d.to_string());
    }
    let ac = o.i64_or("channels", 0);
    if ac > 0 {
        a.p("-ac").p(ac.to_string());
    }
    Ok(())
}

// ───────────────────────── argument building ─────────────────────────

fn is_anim(id: &str) -> bool {
    ANIM.contains(&id)
}

fn is_still(to: &str, o: &Options) -> bool {
    FRAME_TARGETS.contains(&to) || (to == "webp" && !o.bool_or("animated", true))
}

/// Build the full FFmpeg command line (without the program) for one conversion.
pub(crate) fn build_args(input: &Path, output: &Path, from: &str, to: &str, o: &Options) -> Result<Vec<OsString>> {
    let mut a = Args(Vec::new());
    a.many(&["-hide_banner", "-nostdin", "-v", "error", "-progress", "pipe:1", "-nostats", "-y"]);

    let (start, dur) = trim_window(o)?;
    let width = o.i64_or("width", 0).max(0);
    let height = o.i64_or("height", 0).max(0);
    let fps = o.f64_or("fps", 0.0).max(0.0);

    if is_still(to, o) {
        // Single still frame at `at` seconds.
        let at = match time_opt(o, "at")? {
            Some((s, _)) => s,
            None => "0".to_string(),
        };
        a.p("-ss").p(at).p("-i").p(input.as_os_str()).many(&["-map", "0:v:0", "-frames:v", "1", "-an"]);
        if let Some(f) = scale_filter(width, height, false) {
            a.p("-vf").p(f);
        }
        let q = clamp_q(o);
        match to {
            "jpg" => {
                let qv = 2 + ((100 - q) as f64 * 0.29).round() as i64;
                a.many(&["-c:v", "mjpeg", "-pix_fmt", "yuvj420p"]).p("-q:v").p(qv.to_string());
                a.many(&["-update", "1", "-f", "image2"]);
            }
            "png" => {
                a.many(&["-c:v", "png", "-update", "1", "-f", "image2"]);
            }
            _ => {
                a.many(&["-c:v", "libwebp", "-quality"]).p(q.to_string()).many(&["-f", "webp"]);
            }
        }
        a.p(output.as_os_str());
        return Ok(a.0);
    }

    if let Some((s, _)) = &start {
        a.p("-ss").p(s.as_str());
    }
    a.p("-i").p(input.as_os_str());
    if let Some((d, _)) = &dur {
        a.p("-t").p(d.as_str());
    }

    if let Some(t) = audio_target(to) {
        a.many(&["-map", "0:a:0", "-vn", "-sn", "-dn"]);
        audio_opts(&mut a, o, t.codec, t.ar)?;
        a.p("-f").p(t.muxer);
        a.many(t.extra);
    } else if let Some(t) = video_target(to) {
        a.many(&["-map", "0:v:0"]);
        let no_audio = o.bool_or("no-audio", false) || t.a.is_none();
        if no_audio {
            a.p("-an");
        } else {
            a.p("-map").p("0:a:0?");
        }
        a.many(&["-sn", "-dn"]);
        let q = clamp_q(o);
        let vbr = rate_opt(o, "video-bitrate")?;
        let preset = match opt_str(o, "preset") {
            Some(p) if PRESETS.contains(&p) => p,
            Some(p) => {
                return Err(Error::InvalidOption {
                    key: "preset".into(),
                    message: format!("'{p}' is not one of {}", PRESETS.join(", ")),
                });
            }
            None => "medium",
        };
        a.p("-c:v").p(t.v.encoder());
        match t.v {
            VCodec::H264 => {
                match &vbr {
                    Some(b) => a.many(&["-b:v"]).p(b.as_str()),
                    None => a.p("-crf").p(((51.0 - q as f64 * 0.37).round() as i64).clamp(0, 51).to_string()),
                };
                a.p("-preset").p(preset).many(&["-pix_fmt", "yuv420p"]);
            }
            VCodec::Vp9 => {
                match &vbr {
                    Some(b) => a.many(&["-b:v"]).p(b.as_str()),
                    None => a
                        .many(&["-b:v", "0", "-crf"])
                        .p(((63.0 - q as f64 * 0.45).round() as i64).clamp(0, 63).to_string()),
                };
                let cpu = match preset {
                    "ultrafast" | "superfast" | "veryfast" => 5,
                    "faster" => 4,
                    "fast" => 3,
                    "medium" => 2,
                    "slow" => 1,
                    _ => 0,
                };
                a.many(&["-row-mt", "1", "-deadline", "good", "-cpu-used"]).p(cpu.to_string());
                a.many(&["-pix_fmt", "yuv420p"]);
            }
            VCodec::Mpeg4 | VCodec::Mpeg2 | VCodec::Wmv2 => {
                match &vbr {
                    Some(b) => a.many(&["-b:v"]).p(b.as_str()),
                    None => a.p("-q:v").p((2 + ((100 - q) as f64 * 0.25).round() as i64).clamp(2, 31).to_string()),
                };
                a.many(&["-pix_fmt", "yuv420p"]);
            }
            VCodec::Theora => {
                match &vbr {
                    Some(b) => a.many(&["-b:v"]).p(b.as_str()),
                    None => a.p("-q:v").p(((q as f64 / 10.0).round() as i64).clamp(0, 10).to_string()),
                };
                a.many(&["-pix_fmt", "yuv420p"]);
            }
            VCodec::Raw => {
                a.many(&["-pix_fmt", "yuv420p"]);
            }
        }
        let mut vf = Vec::new();
        if let Some(f) = scale_filter(width, height, true) {
            vf.push(f);
        }
        if fps > 0.0 {
            vf.push(format!("fps={fps}"));
        }
        if !vf.is_empty() {
            a.p("-vf").p(vf.join(","));
        }
        if let (false, Some(codec)) = (no_audio, t.a) {
            audio_opts(&mut a, o, codec, t.ar)?;
        }
        a.many(t.extra);
        a.p("-f").p(t.muxer);
    } else if is_anim(to) {
        let f = if fps > 0.0 { fps } else { 15.0 };
        a.many(&["-map", "0:v:0", "-an", "-sn", "-dn"]);
        let mut vf = format!("fps={f}");
        match to {
            "gif" => {
                let sc = if width > 0 || height > 0 {
                    scale_filter(width, height, false).unwrap_or_default()
                } else {
                    "scale='min(480,iw)':-1".to_string()
                };
                vf.push_str(&format!(",{sc}:flags=lanczos"));
                vf.push_str(",split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse");
                a.p("-vf").p(vf).many(&["-loop", "0", "-f", "gif"]);
            }
            "apng" => {
                if let Some(sc) = scale_filter(width, height, false) {
                    vf.push_str(&format!(",{sc}"));
                }
                a.p("-vf").p(vf).many(&["-c:v", "apng", "-plays", "0", "-f", "apng"]);
            }
            _ => {
                if let Some(sc) = scale_filter(width, height, false) {
                    vf.push_str(&format!(",{sc}"));
                }
                a.p("-vf").p(vf).many(&["-c:v", "libwebp", "-loop", "0", "-lossless", "0", "-quality"]);
                a.p(clamp_q(o).to_string()).many(&["-f", "webp"]);
            }
        }
    } else {
        return Err(Error::Unsupported(format!("FFmpeg cannot write {to} (from {from})")));
    }

    a.p(output.as_os_str());
    Ok(a.0)
}

/// Expected output duration in seconds given the probed input duration and trimming.
pub(crate) fn effective_duration(probed: Option<f64>, start: Option<f64>, dur: Option<f64>) -> Option<f64> {
    let after_start = probed.map(|p| (p - start.unwrap_or(0.0)).max(0.0));
    match (after_start, dur) {
        (Some(a), Some(d)) => Some(a.min(d)),
        (Some(a), None) => Some(a),
        (None, Some(d)) => Some(d),
        (None, None) => None,
    }
    .filter(|v| *v > 0.0)
}

pub(crate) fn parse_progress_line(line: &str, total: Option<f64>) -> Option<f32> {
    let v = line.strip_prefix("out_time_us=")?.trim();
    let us: f64 = v.parse().ok()?;
    let total = total?;
    Some(((us / 1_000_000.0) / total).clamp(0.0, 0.99) as f32)
}

/// Duration of a media file in seconds (via ffprobe).
pub fn probe_duration(input: &Path, ctx: &Ctx) -> Option<f64> {
    let probe = tools::find("ffprobe")?;
    let mut cmd = tools::command(&probe);
    cmd.args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"]).arg(input);
    let out = tools::run("FFprobe", cmd, ctx.cancel_token()).ok()?;
    String::from_utf8_lossy(&out.stdout).trim().lines().next()?.trim().parse::<f64>().ok().filter(|d| *d > 0.0)
}

/// Run ffmpeg with `-progress pipe:1` in the args, reporting progress against `total` seconds.
pub fn run_ffmpeg(path: &Path, args: &[OsString], ctx: &Ctx, total: Option<f64>) -> Result<()> {
    run_ffmpeg_in(path, args, ctx, total, None)
}

/// Like [`run_ffmpeg`], optionally with a working directory (for filters that take relative file names).
pub fn run_ffmpeg_in(path: &Path, args: &[OsString], ctx: &Ctx, total: Option<f64>, cwd: Option<&Path>) -> Result<()> {
    let mut cmd = tools::command(path);
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| Error::tool("FFmpeg", format!("could not start: {e}")))?;
    let stdout = child.stdout.take().expect("piped");
    let mut stderr = child.stderr.take().expect("piped");

    let (tx, rx) = mpsc::channel::<String>();
    let t_out = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(|l| l.ok()) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let t_err = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = stderr.read_to_end(&mut v);
        v
    });

    let kill = |child: &mut std::process::Child| {
        let _ = child.kill();
        let _ = child.wait();
    };
    loop {
        if ctx.is_cancelled() {
            kill(&mut child);
            return Err(Error::Cancelled);
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => {
                if let Some(f) = parse_progress_line(&line, total) {
                    ctx.progress(f);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = loop {
        if ctx.is_cancelled() {
            kill(&mut child);
            return Err(Error::Cancelled);
        }
        match child.try_wait()? {
            Some(s) => break s,
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let _ = t_out.join();
    let err = t_err.join().unwrap_or_default();
    if !status.success() {
        let full = String::from_utf8_lossy(&err);
        if full.contains("0:a:0") && full.contains("matches no streams") {
            return Err(Error::Unsupported("the input has no audio track".into()));
        }
        if full.contains("0:v:0") && full.contains("matches no streams") {
            return Err(Error::Unsupported("the input has no video track".into()));
        }
        let tail = crate::tail_lines(&full, 6);
        return Err(Error::tool("FFmpeg", if tail.is_empty() { format!("exited with {status}") } else { tail }));
    }
    Ok(())
}

// ───────────────────────────── backend ─────────────────────────────

impl Backend for Ffmpeg {
    fn id(&self) -> &'static str {
        "ffmpeg"
    }
    fn name(&self) -> &'static str {
        "FFmpeg"
    }
    fn availability(&self) -> Availability {
        crate::availability("ffmpeg")
    }

    fn edges(&self) -> Vec<Edge> {
        let mut edges = Vec::new();
        let mut add = |from: &[&'static str], to: &[&'static str]| {
            for t in to {
                if !target_encoders_ok(t) {
                    continue;
                }
                for f in from {
                    if f != t {
                        edges.push(Edge::new(f, t, COST_EXTERNAL));
                    }
                }
            }
        };
        let audio_ids: Vec<&'static str> = AUDIO_TARGETS.iter().map(|t| t.id).collect();
        let video_ids: Vec<&'static str> = VIDEO_TARGETS.iter().map(|t| t.id).collect();
        let video_audio_src: Vec<&'static str> = VIDEO_SOURCES.iter().copied().filter(|s| *s != "y4m").collect();

        add(AUDIO_SOURCES, &audio_ids);
        add(&video_audio_src, &audio_ids);
        add(VIDEO_SOURCES, &video_ids);
        add(ANIM, &video_ids);
        add(VIDEO_SOURCES, ANIM);
        add(VIDEO_SOURCES, FRAME_TARGETS);
        // Animation-preserving image <-> image edges; deliberately cheaper than
        // the native (first-frame-only) image converters.
        if ANIM.iter().all(|t| target_encoders_ok(t)) {
            for (f, t) in
                [("gif", "webp"), ("gif", "apng"), ("apng", "gif"), ("apng", "webp"), ("webp", "gif"), ("webp", "apng")]
            {
                edges.push(Edge::new(f, t, 9));
            }
        }
        edges
    }

    fn options(&self, _from: &Format, to: &Format) -> Vec<OptionSpec> {
        let trim = || {
            vec![
                OptionSpec::text("start", "Start at", "", "0:00:05")
                    .help("Skip to this time (seconds or hh:mm:ss)")
                    .advanced(),
                OptionSpec::text("end", "End at", "", "0:01:30")
                    .help("Stop at this time (seconds or hh:mm:ss)")
                    .advanced(),
                OptionSpec::text("duration", "Duration", "", "10")
                    .help("Or convert only this long (overrides End)")
                    .advanced(),
            ]
        };
        let size = || {
            vec![
                OptionSpec::int("width", "Width", 0, 16384, 0).help("0 = keep original"),
                OptionSpec::int("height", "Height", 0, 16384, 0).help("0 = keep original"),
            ]
        };
        let audio = |adv: bool| {
            let mut v = vec![
                OptionSpec::text("bitrate", "Audio bitrate", "", "192k").help("Empty = codec default"),
                OptionSpec::int("sample-rate", "Sample rate (Hz)", 0, 192000, 0).help("0 = keep original"),
                OptionSpec::int("channels", "Channels", 0, 8, 0).help("0 = keep original"),
            ];
            if adv {
                for o in &mut v {
                    o.advanced = true;
                }
            }
            v
        };
        let id = to.id;
        let mut v = Vec::new();
        if audio_target(id).is_some() {
            v.extend(audio(false));
            v.extend(trim());
        } else if video_target(id).is_some() {
            v.push(OptionSpec::int("quality", "Quality", 1, 100, 75).help("Higher is better quality and larger files"));
            v.extend(size());
            v.push(OptionSpec::float("fps", "Frame rate", 0.0, 240.0, 0.0).help("0 = keep original"));
            v.push(OptionSpec::bool("no-audio", "Remove audio", false));
            let presets: Vec<(&str, &str)> = PRESETS.iter().map(|p| (*p, *p)).collect();
            v.push(
                OptionSpec::choice("preset", "Encoder speed", &presets, "medium")
                    .help("Slower presets compress better")
                    .advanced(),
            );
            v.push(OptionSpec::text("video-bitrate", "Video bitrate", "", "2M").help("Overrides quality").advanced());
            v.extend(audio(true));
            v.extend(trim());
        } else if is_anim(id) {
            if id == "webp" {
                v.push(OptionSpec::bool("animated", "Animated", true).help("Off = single still frame"));
                v.push(OptionSpec::int("quality", "Quality", 1, 100, 75));
                v.push(OptionSpec::text("at", "Frame at", "0", "0").help("Time of the still frame when not animated"));
            }
            v.extend(size());
            v.push(OptionSpec::float("fps", "Frame rate", 0.0, 120.0, 15.0));
            v.extend(trim());
        } else {
            v.push(OptionSpec::text("at", "Frame at", "0", "0").help("Time of the frame (seconds or hh:mm:ss)"));
            if id == "jpg" {
                v.push(OptionSpec::int("quality", "Quality", 1, 100, 90));
            }
            v.extend(size());
        }
        v
    }

    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        let path = crate::tool_path("ffmpeg")?;
        let args = build_args(req.input, req.output, req.from.id, req.to.id, req.options)?;
        if let Some(parent) = req.output.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let total = if is_still(req.to.id, req.options) {
            None
        } else {
            let (start, dur) = trim_window(req.options)?;
            let (start, dur) = (start.map(|t| t.1), dur.map(|t| t.1));
            effective_duration(probe_duration(req.input, ctx), start, dur)
        };
        ctx.check_cancel()?;
        let r = run_ffmpeg(&path, &args, ctx, total);
        if r.is_err() {
            let _ = std::fs::remove_file(req.output);
        }
        r?;
        ctx.progress(1.0);
        match std::fs::metadata(req.output) {
            Ok(m) if m.len() > 0 => Ok(vec![req.output.to_path_buf()]),
            _ => Err(Error::tool("FFmpeg", "produced no output")),
        }
    }
}

// ───────────────────────────── tests ─────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use refract_core::{ConvertRequest, Engine};
    use std::process::Command;

    fn args(from: &str, to: &str, o: &Options) -> Vec<String> {
        build_args(Path::new("in.x"), Path::new("out.y"), from, to, o)
            .unwrap()
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect()
    }
    fn has_seq(a: &[String], seq: &[&str]) -> bool {
        a.windows(seq.len()).any(|w| w.iter().zip(seq).all(|(x, y)| x == y))
    }

    #[test]
    fn edges_known() {
        crate::testutil::assert_edges_known(&Ffmpeg);
    }

    #[test]
    fn end_becomes_a_duration() {
        let o = Options::new().with("start", "1:00").with("end", "1:30.5");
        let a = args("mp4", "mp3", &o);
        assert!(has_seq(&a, &["-ss", "1:00", "-i", "in.x", "-t", "30.500"]));
        let o = Options::new().with("end", "10");
        assert!(has_seq(&args("mp4", "mp3", &o), &["-t", "10.000"]));
        let o = Options::new().with("start", "5").with("end", "5");
        assert!(build_args(Path::new("a"), Path::new("b"), "mp4", "mp3", &o).is_err());
        let o = Options::new().with("end", "1:xx");
        assert!(build_args(Path::new("a"), Path::new("b"), "mp4", "mp3", &o).is_err());
        // an explicit duration wins over end
        let o = Options::new().with("end", "99").with("duration", "4");
        assert!(has_seq(&args("mp4", "mp3", &o), &["-t", "4"]));
    }

    #[test]
    fn time_parsing() {
        assert_eq!(parse_time("90"), Some(90.0));
        assert_eq!(parse_time("1:30"), Some(90.0));
        assert_eq!(parse_time("01:00:01.5"), Some(3601.5));
        assert_eq!(parse_time("-3"), None);
        assert_eq!(parse_time("a"), None);
        assert_eq!(parse_time("1:2:3:4"), None);
    }

    #[test]
    fn durations() {
        assert_eq!(effective_duration(Some(10.0), Some(2.0), None), Some(8.0));
        assert_eq!(effective_duration(Some(10.0), None, Some(3.0)), Some(3.0));
        assert_eq!(effective_duration(None, None, None), None);
        assert_eq!(parse_progress_line("out_time_us=1000000", Some(2.0)), Some(0.5));
        assert_eq!(parse_progress_line("frame=3", Some(2.0)), None);
    }

    #[test]
    fn encoder_listing() {
        let s = " Encoders:\n V..... = Video\n ------\n V....D libx264              libx264 H.264\n A....D aac   AAC\n";
        let e = parse_encoders(s);
        assert!(e.contains("libx264") && e.contains("aac"));
        assert_eq!(e.len(), 2);
    }

    #[test]
    fn mp4_args() {
        let o = Options::new().with("quality", "100").with("width", "640");
        let a = args("mkv", "mp4", &o);
        assert!(has_seq(&a, &["-c:v", "libx264"]));
        assert!(has_seq(&a, &["-crf", "14"]));
        assert!(has_seq(&a, &["-movflags", "+faststart"]));
        assert!(has_seq(&a, &["-pix_fmt", "yuv420p"]));
        assert!(has_seq(&a, &["-vf", "scale=640:-2"]));
        assert!(has_seq(&a, &["-c:a", "aac"]));
        assert_eq!(a.last().unwrap(), "out.y");
    }

    #[test]
    fn webm_args() {
        let a = args("mp4", "webm", &Options::new());
        assert!(has_seq(&a, &["-c:v", "libvpx-vp9"]));
        assert!(has_seq(&a, &["-b:v", "0", "-crf"]));
        assert!(has_seq(&a, &["-c:a", "libopus"]));
        assert!(has_seq(&a, &["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"]));
    }

    #[test]
    fn trim_and_noaudio() {
        let o = Options::new().with("start", "1").with("duration", "0:02").with("no-audio", "true").with("fps", "12");
        let a = args("mp4", "mkv", &o);
        let ss = a.iter().position(|x| x == "-ss").unwrap();
        let i = a.iter().position(|x| x == "-i").unwrap();
        assert!(ss < i);
        assert!(has_seq(&a, &["-t", "0:02"]));
        assert!(a.contains(&"-an".to_string()));
        assert!(!a.iter().any(|x| x == "0:a:0?"));
        assert!(a.iter().any(|x| x.contains("fps=12")));
    }

    #[test]
    fn audio_args() {
        let a = args("mp4", "mp3", &Options::new().with("bitrate", "128k").with("channels", "1"));
        assert!(has_seq(&a, &["-vn"]));
        assert!(has_seq(&a, &["-c:a", "libmp3lame"]));
        assert!(has_seq(&a, &["-b:a", "128k"]));
        assert!(has_seq(&a, &["-ac", "1"]));
        assert!(has_seq(&a, &["-f", "mp3"]));
        let a = args("wav", "amr", &Options::new().with("sample-rate", "44100"));
        let last_ar = a.iter().rposition(|x| x == "-ar").unwrap();
        assert_eq!(a[last_ar + 1], "8000"); // forced value wins
        let a = args("wav", "dts", &Options::new());
        assert!(has_seq(&a, &["-strict", "-2"]));
    }

    #[test]
    fn anim_and_frame_args() {
        let a = args("mp4", "gif", &Options::new());
        assert!(a.iter().any(|x| x.contains("palettegen")));
        assert!(has_seq(&a, &["-f", "gif"]));
        let a = args("mp4", "png", &Options::new().with("at", "1.5"));
        assert!(has_seq(&a, &["-ss", "1.5", "-i"]));
        assert!(has_seq(&a, &["-frames:v", "1"]));
        let a = args("mp4", "webp", &Options::new().with("animated", "false"));
        assert!(has_seq(&a, &["-frames:v", "1"]));
        let a = args("mp4", "webp", &Options::new());
        assert!(has_seq(&a, &["-loop", "0"]));
    }

    #[test]
    fn rejects_bad_options() {
        let bad = |k: &str, v: &str, to: &str| {
            build_args(Path::new("a"), Path::new("b"), "mp4", to, &Options::new().with(k, v)).is_err()
        };
        assert!(bad("bitrate", "-evil", "mp3"));
        assert!(bad("start", "soon", "mp3"));
        assert!(bad("preset", "warp", "mp4"));
        assert!(bad("video-bitrate", "x", "mp4"));
    }

    // ───────────── integration (needs a real ffmpeg) ─────────────

    fn ffmpeg_ready() -> bool {
        tools::find("ffmpeg").is_some()
    }

    fn make_video(dir: &Path) -> PathBuf {
        let p = dir.join("src.mp4");
        let st = Command::new(tools::find("ffmpeg").unwrap())
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=160x120:rate=10:duration=1", "-f", "lavfi"])
            .args(["-i", "sine=frequency=440:duration=1", "-shortest", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .args(["-c:a", "aac"])
            .arg(&p)
            .status()
            .unwrap();
        assert!(st.success());
        p
    }

    fn convert(engine: &Engine, input: &Path, to: &'static str, out: &Path) -> Vec<PathBuf> {
        let rep = engine
            .convert(
                &ConvertRequest {
                    input: input.to_path_buf(),
                    output: out.to_path_buf(),
                    from: refract_core::format::from_path(input).map(|f| f.id),
                    to,
                    options: Options::new(),
                    overwrite: true,
                },
                &|_| {},
                &refract_core::CancelToken::new(),
            )
            .unwrap_or_else(|e| panic!("convert to {to} failed: {e}"));
        for o in &rep.outputs {
            assert!(std::fs::metadata(o).map(|m| m.len() > 0).unwrap_or(false), "{} empty", o.display());
        }
        rep.outputs
    }

    #[test]
    fn real_conversions() {
        if !ffmpeg_ready() {
            eprintln!("ffmpeg not installed; skipping");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let src = make_video(dir.path());
        let engine = Engine::new(vec![std::sync::Arc::new(Ffmpeg)]);
        for (to, name) in [
            ("webm", "o.webm"),
            ("mp3", "o.mp3"),
            ("gif", "o.gif"),
            ("png", "o.png"),
            ("mkv", "o.mkv"),
            ("3gp", "o.3gp"),
            ("mpeg", "o.mpeg"),
            ("ogv", "o.ogv"),
        ] {
            if target_encoders_ok(to) {
                convert(&engine, &src, to, &dir.path().join(name));
            }
        }
        let mp3 = dir.path().join("o.mp3");
        convert(&engine, &mp3, "wav", &dir.path().join("o.wav"));
        convert(&engine, &mp3, "flac", &dir.path().join("o.flac"));
    }

    #[test]
    fn real_audio_targets() {
        if !ffmpeg_ready() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let src = make_video(dir.path());
        let engine = Engine::new(vec![std::sync::Arc::new(Ffmpeg)]);
        let wav = dir.path().join("a.wav");
        convert(&engine, &src, "wav", &wav);
        for t in AUDIO_TARGETS {
            if t.id == "wav" || !has_encoder(t.codec) {
                continue;
            }
            convert(&engine, &wav, t.id, &dir.path().join(format!("a.{}", t.id)));
        }
    }

    #[test]
    fn real_video_targets() {
        if !ffmpeg_ready() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let src = make_video(dir.path());
        let engine = Engine::new(vec![std::sync::Arc::new(Ffmpeg)]);
        for t in VIDEO_TARGETS {
            if t.id == "mp4" || !target_encoders_ok(t.id) {
                continue;
            }
            convert(&engine, &src, t.id, &dir.path().join(format!("v.{}", t.id)));
        }
    }

    #[test]
    fn cancel_is_honoured() {
        if !ffmpeg_ready() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let src = make_video(dir.path());
        let engine = Engine::new(vec![std::sync::Arc::new(Ffmpeg)]);
        let tok = refract_core::CancelToken::new();
        tok.cancel();
        let r = engine.convert(
            &ConvertRequest {
                input: src,
                output: dir.path().join("c.webm"),
                from: None,
                to: "webm",
                options: Options::new(),
                overwrite: true,
            },
            &|_| {},
            &tok,
        );
        assert!(matches!(r, Err(Error::Cancelled)));
    }
}
