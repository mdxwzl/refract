//! Audio tools on `FFmpeg`: loudness normalizing (EBU R128), trim, fades, silence removal, volume, speed, pitch,
//! channel / sample-rate conversion, joining and splitting.
//!
//! Every operation takes `input`, `output`, an options value and a [`Ctx`] (progress, cancel, scratch folder). The
//! output container and codec follow the extension of `output` (mp3, m4a, opus, ogg, flac, wav); use
//! [`target_ext`] to keep the input's format or apply a `--to` choice, and [`derived_name`] for `-normalized` style
//! names. Argument vectors are built by pure functions so they can be unit-tested without `FFmpeg`.

use crate::ffmpeg::run_ffmpeg_in;
pub use crate::video_tools::derived_name;
pub use crate::video_tools::parse_range as parse_time_range;
use crate::video_tools::{atempo_chain, base_args, check_input, ffmpeg, invalid, os, parse_range, secs};
use refract_core::{CancelToken, Ctx, Error, Result, tools};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Name suffixes the tools use (`<stem><suffix>.<ext>`).
pub mod suffix {
    pub const NORMALIZED: &str = "-normalized";
    pub const TRIMMED: &str = "-trimmed";
    pub const FADED: &str = "-faded";
    pub const NOSILENCE: &str = "-nosilence";
    pub const VOLUME: &str = "-volume";
    pub const SPEED: &str = "-speed";
    pub const PITCH: &str = "-pitch";
    pub const MONO: &str = "-mono";
    pub const STEREO: &str = "-stereo";
    pub const JOINED: &str = "-joined";
}

/// Formats the audio tools write.
pub const AUDIO_OUT_FORMATS: &[&str] = &["mp3", "m4a", "opus", "ogg", "flac", "wav"];

/// Codec arguments for an output extension.
pub fn codec_args(ext: &str) -> Result<Vec<OsString>> {
    Ok(match ext.to_ascii_lowercase().as_str() {
        "mp3" => os(&["-c:a", "libmp3lame", "-q:a", "2"]),
        "m4a" => os(&["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]),
        "opus" => os(&["-c:a", "libopus", "-b:a", "128k"]),
        "ogg" => os(&["-c:a", "libvorbis", "-q:a", "5"]),
        "flac" => os(&["-c:a", "flac"]),
        "wav" => os(&["-c:a", "pcm_s16le"]),
        other => {
            return Err(Error::Unsupported(format!(
                "cannot write audio as '{other}' (use {})",
                AUDIO_OUT_FORMATS.join(", ")
            )));
        }
    })
}

/// Canonical output extension of an input file name, when the tools can write it.
fn canonical_ext(ext: &str) -> Option<&'static str> {
    Some(match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "mp3" => "mp3",
        "m4a" | "aac" | "mp4" | "m4b" => "m4a",
        "opus" => "opus",
        "ogg" | "oga" => "ogg",
        "flac" => "flac",
        "wav" | "wave" => "wav",
        _ => return None,
    })
}

/// The extension an edited file gets: `to` when given (validated), else the input's when writable, else `mp3`.
pub fn target_ext(input: &Path, to: Option<&str>) -> Result<String> {
    if let Some(t) = to.map(str::trim).filter(|t| !t.is_empty()) {
        return canonical_ext(t).map(str::to_string).ok_or_else(|| {
            invalid("to", format!("'{t}' is not an audio format the tools write ({})", AUDIO_OUT_FORMATS.join(", ")))
        });
    }
    let ext = input.extension().and_then(|e| e.to_str()).unwrap_or("");
    Ok(canonical_ext(ext).unwrap_or("mp3").to_string())
}

/// Parse a length such as `90`, `1:30`, `90s`, `10m`, `1.5h`.
pub fn parse_span(s: &str) -> Result<f64> {
    let t = s.trim().to_ascii_lowercase();
    let (num, mul) = match t.chars().last() {
        Some('s') => (&t[..t.len() - 1], 1.0),
        Some('m') => (&t[..t.len() - 1], 60.0),
        Some('h') => (&t[..t.len() - 1], 3600.0),
        _ => (t.as_str(), 1.0),
    };
    let v = if mul == 1.0 && num.contains(':') {
        parse_range(None, Some(num)).ok().and_then(|r| r.1)
    } else {
        num.trim().parse::<f64>().ok().map(|v| v * mul)
    };
    v.filter(|v| v.is_finite() && *v > 0.0)
        .ok_or_else(|| invalid("every", format!("'{s}' is not a length (use 90, 90s, 10m, 1.5h or 1:30)")))
}

// ───────────────────────────── probing ─────────────────────────────

/// What ffprobe says about the first audio stream.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioInfo {
    /// Seconds, when known.
    pub duration: Option<f64>,
    pub sample_rate: u32,
    pub channels: u32,
}

/// Parse `ffprobe -of json` output (`streams` with the first audio stream, `format.duration`).
pub fn parse_audio_probe(json: &str) -> Option<AudioInfo> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let s = v.get("streams")?.as_array()?.first()?;
    let num = |k: &str| match s.get(k)? {
        serde_json::Value::String(t) => t.parse::<u32>().ok(),
        x => x.as_u64().map(|n| n as u32),
    };
    let duration = v
        .get("format")
        .and_then(|f| f.get("duration"))
        .and_then(|d| d.as_str())
        .and_then(|d| d.parse::<f64>().ok())
        .filter(|d| *d > 0.0);
    Some(AudioInfo {
        duration,
        sample_rate: num("sample_rate").filter(|r| *r > 0).unwrap_or(44100),
        channels: num("channels").unwrap_or(2).max(1),
    })
}

/// Probe the first audio stream with ffprobe.
pub fn probe_audio(input: &Path, cancel: &CancelToken) -> Result<AudioInfo> {
    let exe = tools::find("ffprobe")
        .ok_or_else(|| Error::tool("FFprobe", format!("is not installed. {}", tools::install_hint("ffprobe"))))?;
    let mut cmd = tools::command(&exe);
    cmd.args([
        "-v",
        "error",
        "-select_streams",
        "a:0",
        "-show_entries",
        "stream=sample_rate,channels:format=duration",
        "-of",
        "json",
    ])
    .arg(input);
    let out = tools::run("FFprobe", cmd, cancel)?;
    parse_audio_probe(&String::from_utf8_lossy(&out.stdout))
        .ok_or_else(|| Error::Unsupported(format!("{}: no audio track FFmpeg can read", input.display())))
}

// ───────────────────────────── shared argument builder ─────────────────────────────

/// One re-encoding `FFmpeg` run: optional seek (`-ss`/`-t` on the input), an audio filter, sample rate and channel
/// count; the codec comes from the output extension. Cover art, subtitles and data streams are dropped.
pub fn edit_args(
    input: &Path,
    output: &Path,
    seek: Option<(f64, Option<f64>)>,
    filter: Option<&str>,
    sample_rate: Option<u32>,
    channels: Option<u32>,
) -> Result<Vec<OsString>> {
    let ext = output.extension().and_then(|e| e.to_str()).unwrap_or("");
    let mut a = base_args();
    if let Some((start, dur)) = seek {
        if start > 0.0 {
            a.extend(os(&["-ss", &secs(start)]));
        }
        if let Some(d) = dur {
            a.extend(os(&["-t", &secs(d)]));
        }
    }
    a.push("-i".into());
    a.push(input.as_os_str().to_owned());
    a.extend(os(&["-map", "0:a:0", "-vn", "-sn", "-dn"]));
    if let Some(f) = filter {
        a.extend(os(&["-af", f]));
    }
    if let Some(r) = sample_rate {
        a.extend(os(&["-ar", &r.to_string()]));
    }
    if let Some(c) = channels {
        a.extend(os(&["-ac", &c.to_string()]));
    }
    a.extend(codec_args(ext)?);
    a.push(output.as_os_str().to_owned());
    Ok(a)
}

struct Edit<'a> {
    seek: Option<(f64, Option<f64>)>,
    filter: Option<&'a str>,
    sample_rate: Option<u32>,
    channels: Option<u32>,
    total: Option<f64>,
}

fn run_edit(input: &Path, output: &Path, e: Edit, ctx: &Ctx) -> Result<()> {
    let args = edit_args(input, output, e.seek, e.filter, e.sample_rate, e.channels)?;
    ctx.check_cancel()?;
    run_ffmpeg_in(&ffmpeg()?, &args, ctx, e.total, None)
}

fn filter_edit<'a>(filter: &'a str, total: Option<f64>) -> Edit<'a> {
    Edit { seek: None, filter: Some(filter), sample_rate: None, channels: None, total }
}

fn duration_of(input: &Path, ctx: &Ctx) -> Option<f64> {
    crate::probe_duration(input, ctx)
}

// ───────────────────────────── loudness ─────────────────────────────

/// Loudness target presets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LoudnessTarget {
    /// -14 LUFS (Spotify, `YouTube`, Apple Music).
    Streaming,
    /// -16 LUFS (podcasts).
    Podcast,
    /// -23 LUFS (EBU R128 broadcast).
    Broadcast,
    /// Any integrated loudness from -70 to -5 LUFS.
    Custom(f64),
}

impl LoudnessTarget {
    pub fn lufs(self) -> f64 {
        match self {
            Self::Streaming => -14.0,
            Self::Podcast => -16.0,
            Self::Broadcast => -23.0,
            Self::Custom(v) => v,
        }
    }
    /// `streaming`, `podcast`, `broadcast` or a number such as `-14` / `-18.5`.
    pub fn parse(s: &str) -> Result<Self> {
        let t = s.trim().to_ascii_lowercase();
        match t.as_str() {
            "streaming" | "stream" => Ok(Self::Streaming),
            "podcast" => Ok(Self::Podcast),
            "broadcast" | "ebu" | "r128" => Ok(Self::Broadcast),
            _ => t
                .trim_end_matches("lufs")
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| (-70.0..=-5.0).contains(v))
                .map(Self::Custom)
                .ok_or_else(|| {
                    invalid(
                        "target",
                        format!("'{s}' is not streaming, podcast, broadcast or a LUFS value from -70 to -5"),
                    )
                }),
        }
    }
}

#[derive(Debug, Clone)]
pub struct NormalizeOptions {
    pub target: LoudnessTarget,
    /// True-peak ceiling in dBTP.
    pub true_peak: f64,
    /// Target loudness range.
    pub lra: f64,
}

impl Default for NormalizeOptions {
    fn default() -> Self {
        Self { target: LoudnessTarget::Streaming, true_peak: -1.0, lra: 11.0 }
    }
}

/// Values from a `loudnorm` measuring run.
#[derive(Debug, Clone, PartialEq)]
pub struct Loudness {
    pub integrated: f64,
    pub true_peak: f64,
    pub lra: f64,
    pub threshold: f64,
    pub offset: f64,
}

/// Before/after report of [`normalize`].
#[derive(Debug, Clone, PartialEq)]
pub struct LoudnessReport {
    pub target_lufs: f64,
    pub input_lufs: f64,
    pub input_true_peak: f64,
    pub input_lra: f64,
    pub output_lufs: f64,
    pub output_true_peak: f64,
}

/// Parse the JSON block `loudnorm=print_format=json` prints at the end of `FFmpeg`'s log.
pub fn parse_loudnorm(log: &str) -> Option<Loudness> {
    let end = log.rfind('}')?;
    let start = log[..end].rfind('{')?;
    let v: serde_json::Value = serde_json::from_str(&log[start..=end]).ok()?;
    let num = |k: &str| match v.get(k)? {
        serde_json::Value::String(s) => s.trim().parse::<f64>().ok(),
        x => x.as_f64(),
    };
    Some(Loudness {
        integrated: num("input_i")?,
        true_peak: num("input_tp")?,
        lra: num("input_lra")?,
        threshold: num("input_thresh")?,
        offset: num("target_offset")?,
    })
}

fn validate_normalize(o: &NormalizeOptions) -> Result<()> {
    if !(-70.0..=-5.0).contains(&o.target.lufs()) {
        return Err(invalid("target", "the loudness target must be between -70 and -5 LUFS"));
    }
    if !(-9.0..=0.0).contains(&o.true_peak) {
        return Err(invalid("true-peak", "the true-peak ceiling must be between -9 and 0 dBTP"));
    }
    if !(1.0..=50.0).contains(&o.lra) {
        return Err(invalid("lra", "the loudness range must be between 1 and 50 LU"));
    }
    Ok(())
}

/// `loudnorm` filter for the measuring pass.
pub fn loudnorm_measure_filter(o: &NormalizeOptions) -> String {
    format!("loudnorm=I={}:TP={}:LRA={}:print_format=json", secs(o.target.lufs()), secs(o.true_peak), secs(o.lra))
}

/// `loudnorm` filter for the applying pass, fed with the first pass' measurements (linear gain when possible).
pub fn loudnorm_apply_filter(o: &NormalizeOptions, m: &Loudness) -> String {
    format!(
        "loudnorm=I={}:TP={}:LRA={}:measured_I={}:measured_TP={}:measured_LRA={}:measured_thresh={}:offset={}:linear=true",
        secs(o.target.lufs()),
        secs(o.true_peak),
        secs(o.lra),
        secs(m.integrated),
        secs(m.true_peak),
        secs(m.lra),
        secs(m.threshold),
        secs(m.offset),
    )
}

/// Arguments of a measuring run: decode, run `filter`, discard. `-v info` so loudnorm's report reaches stderr.
pub fn measure_args(input: &Path, filter: &str) -> Vec<OsString> {
    let mut a = os(&["-hide_banner", "-nostdin", "-v", "info", "-nostats", "-i"]);
    a.push(input.as_os_str().to_owned());
    a.extend(os(&["-map", "0:a:0", "-vn", "-af", filter, "-f", "null", "-"]));
    a
}

/// Measure integrated loudness, true peak and range of a file.
pub fn measure_loudness(input: &Path, o: &NormalizeOptions, ctx: &Ctx) -> Result<Loudness> {
    check_input(input)?;
    let mut cmd = tools::command(&ffmpeg()?);
    cmd.args(measure_args(input, &loudnorm_measure_filter(o)));
    let out = tools::run("FFmpeg", cmd, ctx.cancel_token())?;
    let m = parse_loudnorm(&String::from_utf8_lossy(&out.stderr))
        .ok_or_else(|| Error::tool("FFmpeg", "did not report a loudness measurement"))?;
    if !m.integrated.is_finite() || m.integrated < -69.0 {
        return Err(Error::Unsupported("the audio is silent (or far too quiet), so it cannot be normalized".into()));
    }
    Ok(m)
}

/// EBU R128 two-pass loudness normalization. Pass one measures, pass two applies the measured values (a plain gain
/// when the range allows it, so the dynamics are kept); the result is measured again for the report.
pub fn normalize(input: &Path, output: &Path, o: &NormalizeOptions, ctx: &Ctx) -> Result<LoudnessReport> {
    check_input(input)?;
    validate_normalize(o)?;
    let info = probe_audio(input, ctx.cancel_token())?;
    let before = measure_loudness(input, o, ctx)?;
    ctx.progress(0.3);
    let filter = loudnorm_apply_filter(o, &before);
    let total = info.duration.or_else(|| duration_of(input, ctx));
    {
        let scaled = |f: f32| ctx.progress(0.3 + f * 0.6);
        let sub = Ctx::new(&scaled, ctx.cancel_token(), ctx.scratch);
        // loudnorm resamples to 192 kHz internally; keep the source rate.
        let e = Edit { seek: None, filter: Some(&filter), sample_rate: Some(info.sample_rate), channels: None, total };
        run_edit(input, output, e, &sub)?;
    }
    ctx.check_cancel()?;
    let after = measure_loudness(output, o, ctx)?;
    ctx.progress(1.0);
    Ok(LoudnessReport {
        target_lufs: o.target.lufs(),
        input_lufs: before.integrated,
        input_true_peak: before.true_peak,
        input_lra: before.lra,
        output_lufs: after.integrated,
        output_true_peak: after.true_peak,
    })
}

// ───────────────────────────── trim / fade / silence ─────────────────────────────

/// Accurate (re-encoding) cut. Times are seconds or m:ss; empty = from the start / to the end.
#[derive(Debug, Clone, Default)]
pub struct TrimOptions {
    pub start: Option<String>,
    pub end: Option<String>,
}

pub fn trim(input: &Path, output: &Path, o: &TrimOptions, ctx: &Ctx) -> Result<()> {
    check_input(input)?;
    let (start, end) = parse_range(o.start.as_deref(), o.end.as_deref())?;
    if start == 0.0 && end.is_none() {
        return Err(invalid("start", "give a start and/or an end time"));
    }
    let total = duration_of(input, ctx);
    let end = match (end, total) {
        (Some(e), Some(t)) => Some(e.min(t)),
        (e, _) => e,
    };
    let len = match (end, total) {
        (Some(e), _) => Some(e - start),
        (None, Some(t)) => Some(t - start),
        (None, None) => None,
    };
    if let Some(l) = len
        && l <= 0.0
    {
        return Err(invalid("start", "the start is past the end of the audio"));
    }
    let e = Edit {
        seek: Some((start, end.map(|e| e - start))),
        filter: None,
        sample_rate: None,
        channels: None,
        total: len,
    };
    run_edit(input, output, e, ctx)
}

#[derive(Debug, Clone, Default)]
pub struct FadeOptions {
    /// Seconds of fade-in at the start (0 = none).
    pub fade_in: f64,
    /// Seconds of fade-out at the end (0 = none).
    pub fade_out: f64,
}

/// `afade` chain; `duration` is needed for the fade-out position.
pub fn fade_filter(o: &FadeOptions, duration: Option<f64>) -> Result<String> {
    if !o.fade_in.is_finite() || !o.fade_out.is_finite() || o.fade_in < 0.0 || o.fade_out < 0.0 {
        return Err(invalid("fade", "fade lengths must be zero or positive seconds"));
    }
    if o.fade_in == 0.0 && o.fade_out == 0.0 {
        return Err(invalid("fade", "give a fade-in and/or a fade-out length"));
    }
    let mut parts = Vec::new();
    if o.fade_in > 0.0 {
        parts.push(format!("afade=t=in:st=0:d={}", secs(o.fade_in)));
    }
    if o.fade_out > 0.0 {
        let total = duration
            .ok_or_else(|| Error::other("cannot tell how long the audio is, so the fade-out cannot be placed"))?;
        if o.fade_in + o.fade_out > total {
            return Err(invalid(
                "fade",
                format!("the fades ({}s) are longer than the audio ({}s)", secs(o.fade_in + o.fade_out), secs(total)),
            ));
        }
        parts.push(format!("afade=t=out:st={}:d={}", secs(total - o.fade_out), secs(o.fade_out)));
    }
    Ok(parts.join(","))
}

pub fn fade(input: &Path, output: &Path, o: &FadeOptions, ctx: &Ctx) -> Result<()> {
    check_input(input)?;
    let total = duration_of(input, ctx);
    let filter = fade_filter(o, total)?;
    run_edit(input, output, filter_edit(&filter, total), ctx)
}

#[derive(Debug, Clone)]
pub struct SilenceOptions {
    /// Anything quieter than this (dB, negative) counts as silence.
    pub threshold_db: f64,
    /// Gaps must last at least this long (seconds) to be removed (ignored when `edges_only`).
    pub min_duration: f64,
    /// Only cut leading and trailing silence; keep the gaps inside.
    pub edges_only: bool,
}

impl Default for SilenceOptions {
    fn default() -> Self {
        Self { threshold_db: -45.0, min_duration: 0.5, edges_only: false }
    }
}

/// `silenceremove` filter (edges only uses the filter twice around `areverse` to trim the end).
pub fn silence_filter(o: &SilenceOptions) -> Result<String> {
    if !(-120.0..0.0).contains(&o.threshold_db) {
        return Err(invalid("threshold", "the silence threshold must be between -120 and -1 dB"));
    }
    if !(0.01..=60.0).contains(&o.min_duration) {
        return Err(invalid("min", "the minimum silence length must be between 0.01 and 60 seconds"));
    }
    let (t, d) = (secs(o.threshold_db), secs(o.min_duration));
    // `start_duration` is consumed from the audio that follows the silence, so keep it tiny; the minimum length
    // only applies to gaps inside (`stop_duration`).
    let edge = format!("silenceremove=start_periods=1:start_duration=0.05:start_threshold={t}dB:detection=peak");
    Ok(if o.edges_only {
        format!("{edge},areverse,{edge},areverse")
    } else {
        format!("{edge}:stop_periods=-1:stop_duration={d}:stop_threshold={t}dB")
    })
}

pub fn remove_silence(input: &Path, output: &Path, o: &SilenceOptions, ctx: &Ctx) -> Result<()> {
    check_input(input)?;
    let filter = silence_filter(o)?;
    run_edit(input, output, filter_edit(&filter, duration_of(input, ctx)), ctx)
}

// ───────────────────────────── volume / speed / pitch ─────────────────────────────

/// `volume=<gain>dB`.
pub fn volume_filter(db: f64) -> Result<String> {
    if !db.is_finite() || !(-60.0..=60.0).contains(&db) {
        return Err(invalid("db", "the gain must be between -60 and +60 dB"));
    }
    Ok(format!("volume={}dB", secs(db)))
}

/// Louder or quieter by `db` decibels (positive values can clip; use [`normalize`] for a safe level).
pub fn change_volume(input: &Path, output: &Path, db: f64, ctx: &Ctx) -> Result<()> {
    check_input(input)?;
    let filter = volume_filter(db)?;
    run_edit(input, output, filter_edit(&filter, duration_of(input, ctx)), ctx)
}

/// Speed filter: `atempo` chain, pitch preserved. 0.5 to 4.
pub fn speed_filter(factor: f64) -> Result<String> {
    if !factor.is_finite() || !(0.5..=4.0).contains(&factor) {
        return Err(invalid("factor", "the speed factor must be between 0.5 and 4"));
    }
    Ok(atempo_chain(factor))
}

pub fn change_speed(input: &Path, output: &Path, factor: f64, ctx: &Ctx) -> Result<()> {
    check_input(input)?;
    let filter = speed_filter(factor)?;
    run_edit(input, output, filter_edit(&filter, duration_of(input, ctx).map(|d| d / factor)), ctx)
}

/// Pitch filter: `asetrate` shifts pitch and tempo, `aresample` returns to the original rate, `atempo` restores
/// the tempo. -12 to +12 semitones.
pub fn pitch_filter(semitones: f64, sample_rate: u32) -> Result<String> {
    if !semitones.is_finite() || !(-12.0..=12.0).contains(&semitones) || semitones == 0.0 {
        return Err(invalid("semitones", "the pitch shift must be between -12 and +12 semitones (not 0)"));
    }
    let shifted = ((sample_rate as f64) * 2f64.powf(semitones / 12.0)).round().max(1.0);
    let ratio = shifted / sample_rate as f64;
    Ok(format!("asetrate={shifted},aresample={sample_rate},{}", atempo_chain(1.0 / ratio)))
}

pub fn shift_pitch(input: &Path, output: &Path, semitones: f64, ctx: &Ctx) -> Result<()> {
    check_input(input)?;
    let info = probe_audio(input, ctx.cancel_token())?;
    let filter = pitch_filter(semitones, info.sample_rate)?;
    let e = Edit {
        seek: None,
        filter: Some(&filter),
        sample_rate: Some(info.sample_rate),
        channels: None,
        total: info.duration,
    };
    run_edit(input, output, e, ctx)
}

// ───────────────────────────── channels / sample rate ─────────────────────────────

#[derive(Debug, Clone, Copy, Default)]
pub struct ConvertOptions {
    /// 1 = mono (stereo is mixed down), 2 = stereo (mono is duplicated); `None` keeps the layout.
    pub channels: Option<u32>,
    /// New sample rate in Hz (8000 to 192000); `None` keeps it.
    pub sample_rate: Option<u32>,
}

pub fn convert_audio(input: &Path, output: &Path, o: &ConvertOptions, ctx: &Ctx) -> Result<()> {
    check_input(input)?;
    if o.channels.is_none() && o.sample_rate.is_none() {
        return Err(invalid("channels", "give a channel count and/or a sample rate"));
    }
    if let Some(c) = o.channels
        && !(1..=2).contains(&c)
    {
        return Err(invalid("channels", "channels must be 1 (mono) or 2 (stereo)"));
    }
    if let Some(r) = o.sample_rate
        && !(8000..=192_000).contains(&r)
    {
        return Err(invalid("sample-rate", "the sample rate must be between 8000 and 192000 Hz"));
    }
    let e = Edit {
        seek: None,
        filter: None,
        sample_rate: o.sample_rate,
        channels: o.channels,
        total: duration_of(input, ctx),
    };
    run_edit(input, output, e, ctx)
}

// ───────────────────────────── join ─────────────────────────────

/// Concat filter graph that brings every input to `rate` Hz and `channels` (1 or 2) first.
pub fn join_filter(n: usize, rate: u32, channels: u32) -> String {
    let layout = if channels == 1 { "mono" } else { "stereo" };
    let mut parts = Vec::new();
    let mut labels = String::new();
    for i in 0..n {
        parts.push(format!("[{i}:a:0]aresample={rate},aformat=sample_fmts=fltp:channel_layouts={layout}[a{i}]"));
        labels.push_str(&format!("[a{i}]"));
    }
    parts.push(format!("{labels}concat=n={n}:v=0:a=1[a]"));
    parts.join(";")
}

pub fn join_args(files: &[PathBuf], output: &Path, rate: u32, channels: u32) -> Result<Vec<OsString>> {
    let ext = output.extension().and_then(|e| e.to_str()).unwrap_or("");
    let mut a = base_args();
    for f in files {
        a.push("-i".into());
        a.push(f.as_os_str().to_owned());
    }
    a.push("-filter_complex".into());
    a.push(join_filter(files.len(), rate, channels).into());
    a.extend(os(&["-map", "[a]"]));
    a.extend(codec_args(ext)?);
    a.push(output.as_os_str().to_owned());
    Ok(a)
}

/// Join audio files in the order given, re-encoded to the format of `output`. Sample rate and channel layout
/// follow the first file (mono stays mono; anything above two channels becomes stereo).
pub fn join(inputs: &[PathBuf], output: &Path, ctx: &Ctx) -> Result<()> {
    if inputs.len() < 2 {
        return Err(Error::other("joining needs at least two audio files"));
    }
    let mut total = 0.0;
    let mut first = None;
    for i in inputs {
        check_input(i)?;
        ctx.check_cancel()?;
        let info = probe_audio(i, ctx.cancel_token())?;
        total += info.duration.unwrap_or(0.0);
        first.get_or_insert(info);
    }
    let first = first.expect("at least two inputs");
    let args = join_args(inputs, output, first.sample_rate, first.channels.min(2))?;
    run_ffmpeg_in(&ffmpeg()?, &args, ctx, (total > 0.0).then_some(total), None)
}

// ───────────────────────────── split ─────────────────────────────

/// A stem for [`split`] whose `-part-01` file does not exist yet: `name`, else `name-2`, `name-3` ...
pub fn split_stem(dir: &Path, stem: &str, ext: &str) -> String {
    let taken = |s: &str| dir.join(format!("{s}-part-01.{ext}")).exists();
    if !taken(stem) {
        return stem.to_string();
    }
    (2..).map(|n| format!("{stem}-{n}")).find(|s| !taken(s)).expect("an unused stem exists")
}

pub fn split_args(input: &Path, dir: &Path, stem: &str, ext: &str, every: f64, copy: bool) -> Result<Vec<OsString>> {
    let mut a = base_args();
    a.push("-i".into());
    a.push(input.as_os_str().to_owned());
    a.extend(os(&["-map", "0:a:0", "-vn", "-sn", "-dn"]));
    if copy {
        a.extend(os(&["-c", "copy"]));
    } else {
        a.extend(codec_args(ext)?);
    }
    a.extend(os(&[
        "-f",
        "segment",
        "-segment_time",
        &secs(every),
        "-segment_start_number",
        "1",
        "-reset_timestamps",
        "1",
    ]));
    a.push(dir.join(format!("{stem}-part-%02d.{ext}")).into_os_string());
    Ok(a)
}

/// Split into chunks of `every` seconds, written as `<dir>/<stem>-part-01.<ext>`, `-part-02` ... The input's own
/// format is copied without re-encoding (cuts land on frame boundaries); another `ext` re-encodes. Returns the
/// parts in order. Use [`split_stem`] to avoid clobbering earlier results.
pub fn split(input: &Path, dir: &Path, stem: &str, ext: &str, every: f64, ctx: &Ctx) -> Result<Vec<PathBuf>> {
    check_input(input)?;
    if !every.is_finite() || every < 1.0 {
        return Err(invalid("every", "chunks must be at least one second long"));
    }
    let total = duration_of(input, ctx);
    if let Some(t) = total
        && t <= every
    {
        return Err(invalid("every", format!("the audio is only {}s long, so there is nothing to split", secs(t))));
    }
    let copy = input.extension().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case(ext));
    std::fs::create_dir_all(dir)?;
    let args = split_args(input, dir, stem, ext, every, copy)?;
    ctx.check_cancel()?;
    run_ffmpeg_in(&ffmpeg()?, &args, ctx, total, None)?;
    let prefix = format!("{stem}-part-");
    let tail = format!(".{ext}");
    let mut parts: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                n.strip_prefix(&prefix)
                    .and_then(|r| r.strip_suffix(&tail))
                    .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
            })
        })
        .collect();
    parts.sort();
    ctx.progress(1.0);
    Ok(parts)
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
    fn targets() {
        assert_eq!(LoudnessTarget::parse("streaming").unwrap().lufs(), -14.0);
        assert_eq!(LoudnessTarget::parse("Podcast").unwrap().lufs(), -16.0);
        assert_eq!(LoudnessTarget::parse("broadcast").unwrap().lufs(), -23.0);
        assert_eq!(LoudnessTarget::parse("-18.5").unwrap(), LoudnessTarget::Custom(-18.5));
        assert!(LoudnessTarget::parse("0").is_err());
        assert!(LoudnessTarget::parse("loud").is_err());
    }

    #[test]
    fn loudnorm_json() {
        let log = "[Parsed_loudnorm_0 @ 000001] \n{\n\t\"input_i\" : \"-27.61\",\n\t\"input_tp\" : \"-4.47\",\n\t\"input_lra\" : \"18.06\",\n\t\"input_thresh\" : \"-39.20\",\n\t\"output_i\" : \"-16.58\",\n\t\"output_tp\" : \"-1.50\",\n\t\"output_lra\" : \"14.78\",\n\t\"output_thresh\" : \"-27.71\",\n\t\"normalization_type\" : \"dynamic\",\n\t\"target_offset\" : \"0.58\"\n}\n";
        let m = parse_loudnorm(log).unwrap();
        assert_eq!(m, Loudness { integrated: -27.61, true_peak: -4.47, lra: 18.06, threshold: -39.20, offset: 0.58 });
        assert!(parse_loudnorm("no json here").is_none());
        let silent = parse_loudnorm(
            "{\"input_i\":\"-inf\",\"input_tp\":\"-inf\",\"input_lra\":\"0.00\",\"input_thresh\":\"-70.00\",\"target_offset\":\"inf\"}",
        )
        .unwrap();
        assert!(!silent.integrated.is_finite());
    }

    #[test]
    fn loudnorm_filters() {
        let o = NormalizeOptions { target: LoudnessTarget::Podcast, ..Default::default() };
        assert_eq!(loudnorm_measure_filter(&o), "loudnorm=I=-16:TP=-1:LRA=11:print_format=json");
        let m = Loudness { integrated: -27.61, true_peak: -4.47, lra: 18.06, threshold: -39.2, offset: 0.58 };
        let f = loudnorm_apply_filter(&o, &m);
        assert!(f.starts_with("loudnorm=I=-16:TP=-1:LRA=11:measured_I=-27.61:measured_TP=-4.47:measured_LRA=18.06"));
        assert!(f.contains("measured_thresh=-39.2:offset=0.58:linear=true"));
        let a = strs(measure_args(Path::new("a.mp3"), &f));
        assert!(has(&a, &["-v", "info"]) && has(&a, &["-f", "null", "-"]));
        assert!(validate_normalize(&NormalizeOptions { true_peak: 3.0, ..Default::default() }).is_err());
    }

    #[test]
    fn edit_command() {
        let a = strs(
            edit_args(
                Path::new("in.wav"),
                Path::new("out.mp3"),
                Some((5.0, Some(10.5))),
                Some("volume=3dB"),
                Some(44100),
                Some(1),
            )
            .unwrap(),
        );
        assert!(has(&a, &["-ss", "5", "-t", "10.5", "-i", "in.wav"]));
        assert!(has(&a, &["-map", "0:a:0", "-vn"]) && has(&a, &["-af", "volume=3dB"]));
        assert!(has(&a, &["-ar", "44100"]) && has(&a, &["-ac", "1"]) && has(&a, &["-c:a", "libmp3lame"]));
        assert_eq!(a.last().unwrap(), "out.mp3");
        assert!(edit_args(Path::new("a.wav"), Path::new("a.xyz"), None, None, None, None).is_err());
    }

    #[test]
    fn fades() {
        let f = fade_filter(&FadeOptions { fade_in: 2.0, fade_out: 3.0 }, Some(30.0)).unwrap();
        assert_eq!(f, "afade=t=in:st=0:d=2,afade=t=out:st=27:d=3");
        assert_eq!(fade_filter(&FadeOptions { fade_in: 1.5, fade_out: 0.0 }, None).unwrap(), "afade=t=in:st=0:d=1.5");
        assert!(fade_filter(&FadeOptions { fade_in: 0.0, fade_out: 3.0 }, None).is_err());
        assert!(fade_filter(&FadeOptions { fade_in: 20.0, fade_out: 20.0 }, Some(30.0)).is_err());
        assert!(fade_filter(&FadeOptions::default(), Some(30.0)).is_err());
    }

    #[test]
    fn silence() {
        let all = silence_filter(&SilenceOptions::default()).unwrap();
        assert_eq!(
            all,
            "silenceremove=start_periods=1:start_duration=0.05:start_threshold=-45dB:detection=peak:stop_periods=-1:stop_duration=0.5:stop_threshold=-45dB"
        );
        let edges =
            silence_filter(&SilenceOptions { edges_only: true, threshold_db: -50.0, min_duration: 0.2 }).unwrap();
        assert!(
            edges.matches("silenceremove=").count() == 2 && edges.contains(",areverse,") && edges.ends_with("areverse")
        );
        assert!(!edges.contains("stop_periods"));
        assert!(silence_filter(&SilenceOptions { threshold_db: 5.0, ..Default::default() }).is_err());
    }

    #[test]
    fn volume_speed_pitch() {
        assert_eq!(volume_filter(3.0).unwrap(), "volume=3dB");
        assert_eq!(volume_filter(-6.5).unwrap(), "volume=-6.5dB");
        assert!(volume_filter(100.0).is_err());
        assert_eq!(speed_filter(1.25).unwrap(), "atempo=1.25");
        assert_eq!(speed_filter(4.0).unwrap(), "atempo=2.0,atempo=2");
        assert_eq!(speed_filter(0.5).unwrap(), "atempo=0.5");
        assert!(speed_filter(0.4).is_err() && speed_filter(5.0).is_err());
        let up = pitch_filter(12.0, 44100).unwrap();
        assert!(up.starts_with("asetrate=88200,aresample=44100,atempo=0.5"));
        let down = pitch_filter(-2.0, 48000).unwrap();
        assert!(down.starts_with("asetrate=42763,aresample=48000,atempo=1.12"), "{down}");
        assert!(pitch_filter(0.0, 44100).is_err() && pitch_filter(13.0, 44100).is_err());
    }

    #[test]
    fn join_command() {
        let f = join_filter(2, 44100, 2);
        assert_eq!(
            f,
            "[0:a:0]aresample=44100,aformat=sample_fmts=fltp:channel_layouts=stereo[a0];[1:a:0]aresample=44100,aformat=sample_fmts=fltp:channel_layouts=stereo[a1];[a0][a1]concat=n=2:v=0:a=1[a]"
        );
        let a =
            strs(join_args(&[PathBuf::from("a.mp3"), PathBuf::from("b.wav")], Path::new("o.ogg"), 48000, 1).unwrap());
        assert_eq!(a.iter().filter(|x| *x == "-i").count(), 2);
        assert!(has(&a, &["-map", "[a]", "-c:a", "libvorbis"]));
        assert!(join_filter(2, 8000, 1).contains("channel_layouts=mono"));
    }

    #[test]
    fn split_command() {
        let a = strs(split_args(Path::new("in.mp3"), Path::new("out"), "talk", "mp3", 600.0, true).unwrap());
        assert!(has(&a, &["-c", "copy", "-f", "segment", "-segment_time", "600"]));
        assert!(has(&a, &["-segment_start_number", "1"]));
        assert!(a.last().unwrap().replace('\\', "/").ends_with("out/talk-part-%02d.mp3"));
        let b = strs(split_args(Path::new("in.wav"), Path::new("."), "x", "opus", 60.0, false).unwrap());
        assert!(has(&b, &["-c:a", "libopus"]));
    }

    #[test]
    fn names_and_formats() {
        assert_eq!(target_ext(Path::new("a.M4A"), None).unwrap(), "m4a");
        assert_eq!(target_ext(Path::new("a.aac"), None).unwrap(), "m4a");
        assert_eq!(target_ext(Path::new("a.wma"), None).unwrap(), "mp3");
        assert_eq!(target_ext(Path::new("a.wav"), Some(".OGG")).unwrap(), "ogg");
        assert!(target_ext(Path::new("a.wav"), Some("aiff")).is_err());
        assert_eq!(derived_name(Path::new("C:/x/talk.mp3"), suffix::NORMALIZED, "mp3"), "talk-normalized.mp3");
    }

    #[test]
    fn spans_and_probe() {
        assert_eq!(parse_span("10m").unwrap(), 600.0);
        assert_eq!(parse_span("90").unwrap(), 90.0);
        assert_eq!(parse_span("1.5h").unwrap(), 5400.0);
        assert_eq!(parse_span("1:30").unwrap(), 90.0);
        assert_eq!(parse_span("30s").unwrap(), 30.0);
        assert!(parse_span("abc").is_err() && parse_span("0").is_err());
        let i = parse_audio_probe(r#"{"streams":[{"sample_rate":"48000","channels":1}],"format":{"duration":"12.5"}}"#)
            .unwrap();
        assert_eq!(i, AudioInfo { duration: Some(12.5), sample_rate: 48000, channels: 1 });
        assert!(parse_audio_probe(r#"{"streams":[],"format":{}}"#).is_none());
    }

    #[test]
    fn split_stems_avoid_existing() {
        let dir = std::env::temp_dir().join(format!("refract-split-stem-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(split_stem(&dir, "talk", "mp3"), "talk");
        std::fs::write(dir.join("talk-part-01.mp3"), b"x").unwrap();
        assert_eq!(split_stem(&dir, "talk", "mp3"), "talk-2");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
