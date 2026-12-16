use refract_core::{Ctx, Error, Options, Result, tools};
use std::ffi::OsString;
use std::path::Path;

pub fn describe(id: &str, o: &Options) -> String {
    let mut p = Vec::new();
    if !matches!(id, "wav" | "flac") {
        p.push(format!("{}k", o.i64_or("bitrate", 128)));
    } else {
        p.push("lossless".to_string());
    }
    match o.str("channels") {
        Some("1") => p.push("mono".into()),
        Some("2") => p.push("stereo".into()),
        _ => {}
    }
    let sr = o.i64_or("sample-rate", 0);
    if sr > 0 {
        p.push(format!("{} Hz", sr));
    }
    p.join(", ")
}

/// (codec, muxer) for an audio format.
fn codec(id: &str) -> Option<(&'static str, &'static str)> {
    Some(match id {
        "mp3" => ("libmp3lame", "mp3"),
        "m4a" => ("aac", "ipod"),
        "ogg" => ("libvorbis", "ogg"),
        "opus" => ("libopus", "opus"),
        "wav" => ("pcm_s16le", "wav"),
        "flac" => ("flac", "flac"),
        _ => return None,
    })
}

pub(crate) fn build_args(input: &Path, output: &Path, id: &str, o: &Options) -> Result<Vec<OsString>> {
    let (c, mux) = codec(id).ok_or_else(|| Error::Unsupported(format!("cannot compress {id} audio")))?;
    let mut a: Vec<OsString> = Vec::new();
    let mut p = |x: &str| a.push(x.into());
    for x in ["-hide_banner", "-nostdin", "-v", "error", "-progress", "pipe:1", "-nostats", "-y", "-i"] {
        p(x);
    }
    a.push(input.as_os_str().to_owned());
    let mut p = |x: &str| a.push(x.into());
    for x in ["-map", "0:a:0", "-vn", "-sn", "-dn", "-c:a", c] {
        p(x);
    }
    if !matches!(id, "wav" | "flac") {
        p("-b:a");
        p(&format!("{}k", o.i64_or("bitrate", 128).clamp(32, 320)));
    }
    if id == "flac" {
        p("-compression_level");
        p("8");
    }
    if let Some(ch @ ("1" | "2")) = o.str("channels") {
        p("-ac");
        p(ch);
    }
    let sr = o.i64_or("sample-rate", 0);
    if sr > 0 {
        p("-ar");
        p(&sr.to_string());
    }
    if o.bool_or("strip-metadata", false) {
        p("-map_metadata");
        p("-1");
    }
    p("-f");
    p(mux);
    a.push(output.as_os_str().to_owned());
    Ok(a)
}

pub fn compress(input: &Path, output: &Path, id: &str, o: &Options, ctx: &Ctx) -> Result<()> {
    let ffmpeg = tools::find("ffmpeg")
        .ok_or_else(|| Error::tool("FFmpeg", "FFmpeg is needed to compress audio. Install it from Settings."))?;
    let total = refract_external::probe_duration(input, ctx);
    refract_external::run_ffmpeg(&ffmpeg, &build_args(input, output, id, o)?, ctx, total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::effective;

    fn args(id: &str, user: &Options) -> Vec<String> {
        build_args(Path::new("a.wav"), Path::new("o.x"), id, &effective(id, 50, user))
            .unwrap()
            .into_iter()
            .map(|s| s.to_string_lossy().into_owned())
            .collect()
    }
    fn has(a: &[String], seq: &[&str]) -> bool {
        a.windows(seq.len()).any(|w| w.iter().zip(seq).all(|(x, y)| x == y))
    }

    #[test]
    fn mp3_options() {
        let a = args(
            "mp3",
            &Options::new().with("channels", "1").with("sample-rate", "22050").with("strip-metadata", "true"),
        );
        assert!(has(&a, &["-c:a", "libmp3lame", "-b:a", "128k"]));
        assert!(has(&a, &["-ac", "1"]) && has(&a, &["-ar", "22050"]) && has(&a, &["-map_metadata", "-1"]));
        assert!(has(&a, &["-f", "mp3"]));
    }

    #[test]
    fn lossless_has_no_bitrate() {
        assert!(!args("flac", &Options::new()).contains(&"-b:a".to_string()));
        assert!(has(&args("wav", &Options::new()), &["-c:a", "pcm_s16le"]));
        assert!(has(&args("opus", &Options::new().with("bitrate", "64")), &["-c:a", "libopus", "-b:a", "64k"]));
    }
}
