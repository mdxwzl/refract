//! Download video or audio from a URL (YouTube and many other sites) with `yt-dlp`.
//!
//! Argument building, progress parsing and JSON parsing are pure functions so they can be unit-tested
//! without the tool or a network.

use refract_core::{CancelToken, Error, Result, tools};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc;
use std::time::Duration;

use crate::{tail_lines, tool_path};

const TOOL: &str = "yt-dlp";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadKind {
    Video,
    Audio,
}

#[derive(Debug, Clone)]
pub struct DownloadRequest {
    pub url: String,
    pub kind: DownloadKind,
    /// Video: `best` (H.264, up to 1080p on YouTube), `2160` (4K, any codec), `1080`, `720`, `480`, `360`. Audio: `best`, `320`, `192`, `128`.
    pub quality: Option<String>,
    pub output_dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UrlInfo {
    pub title: String,
    pub uploader: Option<String>,
    pub duration_sec: Option<f64>,
    pub thumbnail: Option<String>,
}

fn validate_url(url: &str) -> Result<&str> {
    let u = url.trim();
    let lower = u.to_ascii_lowercase();
    if (lower.starts_with("http://") || lower.starts_with("https://"))
        && u.len() > 8
        && !u.contains(char::is_whitespace)
    {
        Ok(u)
    } else {
        Err(Error::other("enter a full http:// or https:// link"))
    }
}

fn digits(q: Option<&str>, allowed: &[&str]) -> Option<String> {
    let q = q?.trim().trim_end_matches(['p', 'P', 'k', 'K']);
    allowed.contains(&q).then(|| q.to_string())
}

/// Full yt-dlp argument vector (URL last, after `--`).
pub fn build_args(req: &DownloadRequest, ffmpeg_dir: Option<&Path>) -> Vec<String> {
    let mut a: Vec<String> = [
        "--no-playlist",
        "--newline",
        "--progress",
        "--no-colors",
        "--no-mtime",
        "--windows-filenames",
        "--no-part",
        "--no-warnings",
        // Paths and titles come back as UTF-8 instead of the console code page.
        "--encoding",
        "utf-8",
        "-P",
    ]
    .map(String::from)
    .into();
    a.push(req.output_dir.to_string_lossy().into_owned());
    a.extend(["-o", "%(title).150B [%(id)s].%(ext)s"].map(String::from));
    a.extend(
        [
            "--progress-template",
            "download:TSP %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s",
            "--print",
            "after_move:filepath",
        ]
        .map(String::from),
    );
    if let Some(dir) = ffmpeg_dir {
        a.push("--ffmpeg-location".into());
        a.push(dir.to_string_lossy().into_owned());
    }
    match req.kind {
        DownloadKind::Video => {
            let q = digits(req.quality.as_deref(), &["2160", "1080", "720", "480", "360"]);
            a.push("-f".into());
            a.push(match q.as_deref() {
                // 4K is only offered as VP9/AV1: take the best stream of any codec (still muxed into MP4).
                Some("2160") => "bv*[height<=2160]+ba[ext=m4a]/bv*[height<=2160]+ba/b".to_string(),
                // Otherwise prefer H.264 so the MP4 plays everywhere, falling back to any codec.
                _ => {
                    let h = q.map(|n| format!("[height<={n}]")).unwrap_or_default();
                    format!("bv*[vcodec^=avc1]{h}+ba[ext=m4a]/bv*[ext=mp4]{h}+ba[ext=m4a]/bv*{h}+ba/b[ext=mp4]{h}/b{h}")
                }
            });
            a.extend(["--merge-output-format", "mp4", "--remux-video", "mp4"].map(String::from));
        }
        DownloadKind::Audio => {
            a.extend(["-x", "--audio-format", "mp3", "--audio-quality"].map(String::from));
            a.push(match digits(req.quality.as_deref(), &["320", "192", "128"]) {
                Some(n) => format!("{n}K"),
                None => "0".into(),
            });
        }
    }
    a.push("--".into());
    a.push(req.url.trim().to_string());
    a
}

/// Parse a `TSP <downloaded> <total> <estimate>` line into `(downloaded, total)` bytes.
pub fn parse_progress(line: &str) -> Option<(f64, Option<f64>)> {
    let mut it = line.trim().strip_prefix("TSP ")?.split_whitespace();
    let num = |s: Option<&str>| s.and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite() && *v >= 0.0);
    let downloaded = num(it.next())?;
    let total = num(it.next()).filter(|t| *t > 0.0);
    let estimate = num(it.next()).filter(|t| *t > 0.0);
    Some((downloaded, total.or(estimate)))
}

/// Maps per-stream progress to one monotonic overall fraction (0.0..=0.9).
struct Tracker {
    phases: f64,
    phase: f64,
    last_bytes: f64,
    reported: f64,
}

impl Tracker {
    fn new(kind: DownloadKind) -> Self {
        Self { phases: if kind == DownloadKind::Video { 2.0 } else { 1.0 }, phase: 0.0, last_bytes: 0.0, reported: 0.0 }
    }
    fn update(&mut self, downloaded: f64, total: Option<f64>) -> f64 {
        if downloaded < self.last_bytes {
            self.phase = (self.phase + 1.0).min(self.phases - 1.0);
        }
        self.last_bytes = downloaded;
        let frac = total.map(|t| (downloaded / t).clamp(0.0, 1.0)).unwrap_or(0.0);
        let overall = (self.phase + frac) / self.phases * 0.9;
        self.reported = self.reported.max(overall);
        self.reported
    }
}

/// Replaces yt-dlp's raw message with an explanation for errors users can act on.
fn friendly(message: &str) -> Option<&'static str> {
    let m = message.to_ascii_lowercase();
    if m.contains("not a bot") {
        Some(
            "YouTube wants to confirm you're not a bot. This usually happens over a VPN or proxy: turn it off \
             (or exclude refract in your VPN's split tunneling) and try again.",
        )
    } else if m.contains("video unavailable") || m.contains("private video") {
        Some("This video is unavailable or private.")
    } else if m.contains("unsupported url") {
        Some("This site or link isn't supported.")
    } else if m.contains("sign in to confirm your age") {
        Some("This video is age-restricted and needs a signed-in account.")
    } else {
        None
    }
}

fn run_error(stderr: &str, status: std::process::ExitStatus) -> Error {
    if let Some(f) = friendly(stderr) {
        return Error::tool(TOOL, f);
    }
    let tail = tail_lines(stderr, 4);
    let tail = tail.lines().map(|l| l.strip_prefix("ERROR: ").unwrap_or(l)).collect::<Vec<_>>().join("\n");
    Error::tool(TOOL, if tail.is_empty() { format!("exited with {status}") } else { tail })
}

/// Download `req.url` into `req.output_dir`; returns the saved file.
pub fn download(req: &DownloadRequest, cancel: &CancelToken, progress: &mut dyn FnMut(f64)) -> Result<PathBuf> {
    validate_url(&req.url)?;
    let exe = tool_path(TOOL)?;
    let ffmpeg = tools::find("ffmpeg");
    if req.kind == DownloadKind::Audio && ffmpeg.is_none() {
        return Err(Error::tool(
            "FFmpeg",
            format!("is not installed (needed for MP3). {}", tools::install_hint("ffmpeg")),
        ));
    }
    std::fs::create_dir_all(&req.output_dir)?;
    let args = build_args(req, ffmpeg.as_deref().and_then(Path::parent));

    let mut cmd = tools::command(&exe);
    cmd.env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1");
    cmd.args(&args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| Error::tool(TOOL, format!("could not start: {e}")))?;
    let stdout = child.stdout.take().ok_or_else(|| Error::tool(TOOL, "no stdout"))?;
    let mut stderr = child.stderr.take().ok_or_else(|| Error::tool(TOOL, "no stderr"))?;

    let t_err = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = stderr.read_to_end(&mut v);
        String::from_utf8_lossy(&v).into_owned()
    });
    let (tx, rx) = mpsc::channel::<String>();
    let t_out = std::thread::spawn(move || {
        for line in BufReader::new(stdout).split(b'\n').map_while(|l| l.ok()) {
            if tx.send(String::from_utf8_lossy(&line).trim().to_string()).is_err() {
                break;
            }
        }
    });

    let mut tracker = Tracker::new(req.kind);
    let mut last_sent = -1.0f64;
    let mut result: Option<PathBuf> = None;
    loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Cancelled);
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) if line.is_empty() => {}
            Ok(line) => {
                if let Some((done, total)) = parse_progress(&line) {
                    let f = tracker.update(done, total);
                    if f - last_sent >= 0.001 {
                        last_sent = f;
                        progress(f);
                    }
                } else if !line.starts_with("TSP ") {
                    if Path::new(&line).is_file() {
                        result = Some(PathBuf::from(&line));
                    }
                    progress(tracker.reported.max(0.95));
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait()?;
    let _ = t_out.join();
    let err_text = t_err.join().unwrap_or_default();
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if !status.success() {
        return Err(run_error(&err_text, status));
    }
    let path = result.ok_or_else(|| Error::tool(TOOL, "finished but did not report an output file"))?;
    progress(1.0);
    Ok(path)
}

/// Title, uploader, duration and thumbnail for a URL (no download).
pub fn url_info(url: &str, cancel: &CancelToken) -> Result<UrlInfo> {
    let url = validate_url(url)?;
    let exe = tool_path(TOOL)?;
    let mut cmd = tools::command(&exe);
    cmd.env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1");
    cmd.args(["-J", "--no-playlist", "--no-warnings", "--encoding", "utf-8", "--"]).arg(url);
    let out = tools::run(TOOL, cmd, cancel).map_err(|e| match e {
        Error::Tool { tool, message } if friendly(&message).is_some() => {
            Error::tool(tool, friendly(&message).unwrap_or_default())
        }
        Error::Tool { tool, message } => {
            let m = message.lines().map(|l| l.strip_prefix("ERROR: ").unwrap_or(l)).collect::<Vec<_>>().join("\n");
            Error::tool(tool, m)
        }
        other => other,
    })?;
    parse_info(&String::from_utf8_lossy(&out.stdout))
}

pub fn parse_info(json: &str) -> Result<UrlInfo> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| Error::tool(TOOL, format!("unreadable response: {e}")))?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::trim).filter(|x| !x.is_empty()).map(String::from);
    let title = s("title").or_else(|| s("fulltitle")).unwrap_or_else(|| "Untitled".into());
    Ok(UrlInfo {
        title,
        uploader: s("uploader").or_else(|| s("channel")),
        duration_sec: v.get("duration").and_then(|d| d.as_f64()).filter(|d| *d >= 0.0),
        thumbnail: s("thumbnail"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_the_bot_check() {
        let e = "ERROR: [youtube] abc: Sign in to confirm you\u{2019}re not a bot. Use --cookies-from-browser";
        assert!(friendly(e).unwrap().contains("VPN"));
        assert!(friendly("ERROR: something else").is_none());
    }

    fn req(kind: DownloadKind, q: Option<&str>) -> DownloadRequest {
        DownloadRequest {
            url: "https://example.com/watch?v=abc".into(),
            kind,
            quality: q.map(String::from),
            output_dir: PathBuf::from("out"),
        }
    }

    fn val<'a>(a: &'a [String], flag: &str) -> &'a str {
        let i = a.iter().position(|x| x == flag).unwrap_or_else(|| panic!("missing {flag}"));
        &a[i + 1]
    }

    #[test]
    fn video_args() {
        let a = build_args(&req(DownloadKind::Video, None), None);
        assert_eq!(val(&a, "-f"), "bv*[vcodec^=avc1]+ba[ext=m4a]/bv*[ext=mp4]+ba[ext=m4a]/bv*+ba/b[ext=mp4]/b");
        assert_eq!(val(&a, "--merge-output-format"), "mp4");
        assert_eq!(val(&a, "--remux-video"), "mp4");
        assert_eq!(val(&a, "-P"), "out");
        assert!(a.contains(&"--no-playlist".to_string()));
        assert!(!a.contains(&"--ffmpeg-location".to_string()));
        assert_eq!(a[a.len() - 2], "--");
        assert_eq!(a[a.len() - 1], "https://example.com/watch?v=abc");
    }

    #[test]
    fn video_quality() {
        let a = build_args(&req(DownloadKind::Video, Some("720")), Some(Path::new("ff")));
        assert_eq!(
            val(&a, "-f"),
            "bv*[vcodec^=avc1][height<=720]+ba[ext=m4a]/bv*[ext=mp4][height<=720]+ba[ext=m4a]/bv*[height<=720]+ba/\
             b[ext=mp4][height<=720]/b[height<=720]"
        );
        let k = build_args(&req(DownloadKind::Video, Some("2160p")), None);
        assert!(val(&k, "-f").starts_with("bv*[height<=2160]"));
        assert_eq!(val(&a, "--ffmpeg-location"), "ff");
        let a = build_args(&req(DownloadKind::Video, Some("best")), None);
        assert!(!val(&a, "-f").contains("height"));
        let a = build_args(&req(DownloadKind::Video, Some("--exec")), None);
        assert!(!val(&a, "-f").contains("exec"));
    }

    #[test]
    fn audio_args() {
        let a = build_args(&req(DownloadKind::Audio, None), None);
        assert!(a.contains(&"-x".to_string()));
        assert_eq!(val(&a, "--audio-format"), "mp3");
        assert_eq!(val(&a, "--audio-quality"), "0");
        let a = build_args(&req(DownloadKind::Audio, Some("192")), None);
        assert_eq!(val(&a, "--audio-quality"), "192K");
        let a = build_args(&req(DownloadKind::Audio, Some("999")), None);
        assert_eq!(val(&a, "--audio-quality"), "0");
    }

    #[test]
    fn progress_lines() {
        assert_eq!(parse_progress("TSP 50 100 NA"), Some((50.0, Some(100.0))));
        assert_eq!(parse_progress("TSP 50 NA 200"), Some((50.0, Some(200.0))));
        assert_eq!(parse_progress("TSP 50 NA NA"), Some((50.0, None)));
        assert_eq!(parse_progress("TSP NA NA NA"), None);
        assert_eq!(parse_progress("C:\\x\\video.mp4"), None);
    }

    #[test]
    fn tracker_is_monotonic() {
        let mut t = Tracker::new(DownloadKind::Video);
        let a = t.update(50.0, Some(100.0));
        let b = t.update(100.0, Some(100.0));
        let c = t.update(10.0, Some(50.0)); // second stream starts
        let d = t.update(50.0, Some(50.0));
        assert!(a <= b && b <= c && c <= d);
        assert!((d - 0.9).abs() < 1e-9);
    }

    #[test]
    fn url_validation() {
        assert!(validate_url("https://youtu.be/x").is_ok());
        assert!(validate_url("  http://a.b/c ").is_ok());
        assert!(validate_url("ftp://a.b").is_err());
        assert!(validate_url("--exec").is_err());
        assert!(validate_url("https://a.b c").is_err());
        assert!(validate_url("https://").is_err());
        assert!(
            download(&req(DownloadKind::Video, None).with_url("file:///x"), &CancelToken::new(), &mut |_| {}).is_err()
        );
    }

    impl DownloadRequest {
        fn with_url(mut self, u: &str) -> Self {
            self.url = u.into();
            self
        }
    }

    #[test]
    fn info_parsing() {
        let j = r#"{"title":"A song","uploader":"Me","duration":212.5,"thumbnail":"https://i/x.jpg","id":"1"}"#;
        let i = parse_info(j).unwrap();
        assert_eq!(i.title, "A song");
        assert_eq!(i.uploader.as_deref(), Some("Me"));
        assert_eq!(i.duration_sec, Some(212.5));
        assert_eq!(i.thumbnail.as_deref(), Some("https://i/x.jpg"));
        let i = parse_info(r#"{"id":"1","duration":null}"#).unwrap();
        assert_eq!(i.title, "Untitled");
        assert!(i.uploader.is_none() && i.duration_sec.is_none());
        assert!(parse_info("nope").is_err());
    }
}
