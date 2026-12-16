//! Video container metadata through ffprobe (read) and ffmpeg stream copy (write, strip).

use crate::{Field, FieldKind, Group, StripOptions, StripReport, dates};
use refract_core::tools;
use refract_core::{CancelToken, Error, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const KEYS: &[&str] = &["title", "creation-time", "comment", "artist"];

fn tool(key: &str) -> Result<PathBuf> {
    tools::find(key).ok_or_else(|| Error::tool(key, format!("is not installed. {}", tools::install_hint("ffmpeg"))))
}

/// All global tags of the container (keys lower-cased).
fn probe(path: &Path) -> Result<BTreeMap<String, String>> {
    let ffprobe = tool("ffprobe")?;
    let mut cmd = tools::command(&ffprobe);
    cmd.args(["-v", "error", "-print_format", "json", "-show_format"]).arg(path);
    let out = tools::run("ffprobe", cmd, &CancelToken::new())?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(Error::other)?;
    let mut map = BTreeMap::new();
    if let Some(tags) = v.pointer("/format/tags").and_then(|t| t.as_object()) {
        for (k, val) in tags {
            if let Some(s) = val.as_str() {
                map.insert(k.to_lowercase(), s.to_string());
            }
        }
    }
    Ok(map)
}

pub fn read(path: &Path) -> Result<Group> {
    let tags = probe(path)?;
    let get = |k: &str| tags.get(k).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    use FieldKind::*;
    let created = get("creation_time").map(|s| dates::from_iso(&s).unwrap_or(s));
    Ok(Group {
        id: "video".into(),
        label: "Video".into(),
        fields: vec![
            Field::new("title", "Title", Text, get("title"), true),
            Field::new("creation-time", "Creation time", Datetime, created, true),
            Field::new("artist", "Artist", Text, get("artist"), true),
            Field::new("comment", "Comment", Text, get("comment"), true),
        ],
    })
}

/// Run ffmpeg into a temp file next to `path` and swap it in.
fn rewrite(path: &Path, extra: &[String], bitexact: bool) -> Result<()> {
    let ffmpeg = tool("ffmpeg")?;
    let ext = path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_extension(format!("refract-tmp.{ext}"));
    let mut cmd = tools::command(&ffmpeg);
    cmd.args(["-y", "-v", "error", "-i"]).arg(path);
    cmd.args(["-map", "0", "-c", "copy", "-ignore_unknown"]);
    if bitexact {
        cmd.args(["-fflags", "+bitexact"]);
    }
    cmd.args(extra).arg(&tmp);
    let res = tools::run("ffmpeg", cmd, &CancelToken::new());
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok(())
}

pub fn write(path: &Path, changes: &BTreeMap<String, Option<String>>) -> Result<()> {
    let mut args: Vec<String> = vec!["-map_metadata".into(), "0".into()];
    for (key, value) in changes {
        let v = value.as_deref().map(str::trim).filter(|v| !v.is_empty());
        let (name, val) = match key.as_str() {
            "creation-time" => ("creation_time", v.map(dates::to_iso_utc).transpose()?),
            "title" | "comment" | "artist" => (key.as_str(), v.map(str::to_string)),
            _ => continue,
        };
        args.push("-metadata".into());
        args.push(format!("{name}={}", val.unwrap_or_default()));
    }
    rewrite(path, &args, false)
}

pub fn strip(path: &Path, opts: &StripOptions) -> Result<StripReport> {
    let tags = probe(path)?;
    let mut report = StripReport::default();
    if opts.gps_only {
        let loc: Vec<&String> =
            tags.keys().filter(|k| k.contains("location") || *k == "com.apple.quicktime.location.iso6709").collect();
        if loc.is_empty() {
            return Ok(report);
        }
        let mut args: Vec<String> = vec!["-map_metadata".into(), "0".into()];
        for k in &loc {
            args.push("-metadata".into());
            args.push(format!("{k}="));
        }
        rewrite(path, &args, false)?;
        report.push("GPS");
        return Ok(report);
    }
    // creation_time / encoder are not interesting to report on their own, but they are removed too.
    if tags.is_empty() {
        return Ok(report);
    }
    rewrite(path, &["-map_metadata".into(), "-1".into()], true)?;
    report.push("global metadata");
    if tags.keys().any(|k| k.contains("location")) {
        report.push("GPS");
    }
    Ok(report)
}
