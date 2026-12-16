//! `refract meta`: show, edit and strip file metadata.

use anyhow::Result;
use refract_meta::{Changes, Kind, Meta, StripOptions};
use std::path::{Path, PathBuf};

use crate::UsageError;
use crate::cli::{MetaArgs, MetaStripArgs, MetaSub};
use crate::ui::{self, bold, dim, table};

/// Returns the process exit code.
pub fn run(a: &MetaArgs) -> Result<i32> {
    if let Some(MetaSub::Strip(s)) = &a.sub {
        return strip(s);
    }
    let file = a.file.as_ref().ok_or_else(|| UsageError("give a file: refract meta <FILE>".into()))?;
    if !a.set.is_empty() || a.all_dates.is_some() {
        let changes = build_changes(file, &a.set, a.all_dates.as_deref())?;
        refract_meta::write(file, &changes).map_err(|e| anyhow::anyhow!("{}: {e}", file.display()))?;
        eprintln!("{} {}", ui::green("updated"), file.display());
    }
    let meta = refract_meta::read(file).map_err(|e| anyhow::anyhow!("{}: {e}", file.display()))?;
    if a.json {
        println!("{}", serde_json::to_string_pretty(&meta)?);
    } else {
        print_meta(&meta);
    }
    Ok(0)
}

/// Map a user-facing key to the field key of this kind of file.
fn resolve_key(kind: Kind, key: &str) -> String {
    let k = key.trim().to_lowercase().replace('_', "-");
    match (kind, k.as_str()) {
        (Kind::Photo, "date" | "taken") => "date-taken".into(),
        (Kind::Photo, "digitized") => "date-digitized".into(),
        (Kind::Video, "date" | "created-at" | "creation" | "creation-date") => "creation-time".into(),
        (Kind::Pdf, "date" | "creation") => "creation-date".into(),
        (Kind::Pdf, "modified-date" | "modification-date") => "mod-date".into(),
        (Kind::Audio, "year") => "date".into(),
        (Kind::Audio, "albumartist") => "album-artist".into(),
        (Kind::Audio, "track-number") => "track".into(),
        (_, "gps" | "location") if kind == Kind::Photo => "gps".into(),
        _ => k,
    }
}

fn build_changes(file: &Path, sets: &[String], all_dates: Option<&str>) -> Result<Changes> {
    let kind = Kind::of(file);
    let mut c = Changes::new();
    for kv in sets {
        let (k, v) = kv.split_once('=').ok_or_else(|| UsageError(format!("expected key=value, got '{kv}'")))?;
        let key = resolve_key(kind, k);
        let v = v.trim();
        if v.is_empty() || (matches!(key.as_str(), "gps" | "cover") && v.eq_ignore_ascii_case("remove")) {
            c.remove(&key);
        } else {
            c.set(&key, v);
        }
    }
    if let Some(d) = all_dates {
        c.set_all_dates(d);
    }
    Ok(c)
}

fn print_meta(m: &Meta) {
    println!("{}  {}", bold(&m.path), dim(format!("({})", m.kind)));
    for g in &m.groups {
        println!("\n{}", bold(&g.label));
        let rows: Vec<Vec<String>> = g
            .fields
            .iter()
            .map(|f| {
                let v = f.value.clone().unwrap_or_else(|| dim("-"));
                let key = if f.editable { f.key.clone() } else { format!("{} (read-only)", f.key) };
                vec![dim(key), v]
            })
            .collect();
        print!("{}", table(&rows, 2));
    }
}

fn expand(patterns: &[String]) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for p in patterns {
        if Path::new(p).exists() || !p.contains(['*', '?', '[']) {
            out.push(PathBuf::from(p));
            continue;
        }
        let mut any = false;
        for e in glob::glob(p).map_err(|e| UsageError(format!("bad pattern '{p}': {e}")))?.flatten() {
            if e.is_file() {
                out.push(e);
                any = true;
            }
        }
        if !any {
            return Err(UsageError(format!("no files match '{p}'")).into());
        }
    }
    Ok(out)
}

fn strip(a: &MetaStripArgs) -> Result<i32> {
    let opts =
        StripOptions { gps_only: a.gps_only, keep_orientation: !a.no_keep_orientation, keep_cover: a.keep_cover };
    let mut failed = 0;
    for f in expand(&a.files)? {
        match refract_meta::strip(&f, &opts) {
            Ok(r) => {
                if a.json {
                    println!("{}", serde_json::json!({ "file": f, "removed": r.removed }));
                } else if r.is_empty() {
                    println!("{} {}", dim("nothing to remove from"), f.display());
                } else {
                    println!("{} {} from {}", ui::green("removed"), r.summary(), f.display());
                }
            }
            Err(e) => {
                eprintln!("{} {}: {e}", ui::err_label(), f.display());
                failed += 1;
            }
        }
    }
    Ok(if failed > 0 { 1 } else { 0 })
}
