//! `refract compress <files>`: same-format compression with a level and advanced options.

use anyhow::Result;
use refract_compress::{Params, compress_noted, default_output, plan};
use refract_core::{CancelToken, Ctx, Engine, Error, format};

use crate::UsageError;
use crate::cli::CompressArgs;
use crate::commands::option_rows;
use crate::presets::{self, PresetKind};
use crate::ui::{self, bold, dim, table};

/// Returns the process exit code (0 all ok, 1 some failed, 130 cancelled).
pub fn run(engine: &Engine, args: &CompressArgs, cancel: &CancelToken) -> Result<i32> {
    if let Some(f) = &args.list_options {
        return list_options(f, args.json);
    }
    let params = build_params(args)?;
    let _ = engine;
    let mut failed = 0;
    let pattern = args.name.as_deref().map(str::trim).unwrap_or("");
    for (idx, input) in args.files.iter().enumerate() {
        let fmt = match refract_core::detect::detect(input) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("{} {}: {e}", ui::err_label(), input.display());
                failed += 1;
                continue;
            }
        };
        let id = format::get(fmt.id).map(|f| f.id).unwrap_or(fmt.id);
        if refract_compress::kind_of(id).is_none() {
            eprintln!("{} {}: {id} files cannot be compressed", ui::err_label(), input.display());
            failed += 1;
            continue;
        }
        let ext = plan(id, &params).output_format;
        let wanted = if pattern.is_empty() {
            default_output(input, args.out.as_deref(), Some(&ext))
        } else {
            crate::convert::named_output(input, &ext, args.out.as_deref(), pattern, idx + 1)
        };
        let output = unique(wanted);
        let scratch = std::env::temp_dir().join(format!("refract-cli-{}", std::process::id()));
        std::fs::create_dir_all(&scratch)?;
        let noop = |_f: f32| {};
        let ctx = Ctx::new(&noop, cancel, &scratch);
        let before = std::fs::metadata(input).map(|m| m.len()).unwrap_or(0);
        let res = compress_noted(input, &output, id, &params, &ctx);
        let _ = std::fs::remove_dir_all(&scratch);
        match res {
            Ok(note) => {
                let after = std::fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
                let pct = if before > 0 { (after as f64 / before as f64 - 1.0) * 100.0 } else { 0.0 };
                eprintln!("{} -> {} bytes ({pct:+.0}%)", before, after);
                if let Some(n) = note {
                    eprintln!("{} {}: {n}", ui::warn_label(), input.display());
                }
                println!("{}", output.display());
            }
            Err(Error::Cancelled) => return Ok(130),
            Err(e) => {
                eprintln!("{} {}: {e}", ui::err_label(), input.display());
                failed += 1;
            }
        }
    }
    Ok(if failed > 0 { 1 } else { 0 })
}

/// Level, preset, `--target-size` and `-o` options merged (explicit flags win over the preset).
fn build_params(args: &CompressArgs) -> Result<Params> {
    let mut params = Params { level: 50, ..Default::default() };
    if let Some(name) = &args.preset {
        let p = presets::get_kind(name, PresetKind::Compress).map_err(|e| UsageError(e.to_string()))?;
        if let Some(l) = p.level {
            params.level = l;
        }
        params.opts.extend(p.options.0);
    }
    if let Some(l) = args.level {
        params.level = l;
    }
    if let Some(mb) = args.target_size {
        if !mb.is_finite() || mb <= 0.0 {
            return Err(UsageError("--target-size must be a number of megabytes above 0".into()).into());
        }
        params.opts.insert("mode".into(), "size".into());
        params.opts.insert("target-size".into(), mb.to_string());
    }
    for kv in &args.options {
        let (k, v) = kv.split_once('=').ok_or_else(|| UsageError(format!("expected key=value, got '{kv}'")))?;
        params.opts.insert(k.trim().to_string(), v.trim().to_string());
    }
    Ok(params)
}

/// `refract compress --list-options <fmt>`.
fn list_options(fmt: &str, json: bool) -> Result<i32> {
    let id = format::get(fmt)
        .map(|f| f.id)
        .ok_or_else(|| UsageError(format!("unknown format '{fmt}' (compressible: {})", COMPRESSIBLE.join(", "))))?;
    if refract_compress::kind_of(id).is_none() {
        return Err(
            UsageError(format!("{id} files cannot be compressed (compressible: {})", COMPRESSIBLE.join(", "))).into()
        );
    }
    let p = plan(id, &Params { level: 50, ..Default::default() });
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "format": id, "options": p.specs, "defaultsAtLevel50": p.values,
            }))?
        );
        return Ok(0);
    }
    println!(
        "{}  {}",
        bold(format!("{id} compression options")),
        dim("(-o key=value; defaults shown are for --level 50 and move with the level)")
    );
    println!();
    let mut rows = vec![vec![dim("key"), dim("values"), dim("default"), dim("description")]];
    for (spec, mut row) in p.specs.iter().zip(option_rows(&p.specs)) {
        if let Some(v) = p.values.get(spec.key).filter(|v| !v.is_empty()) {
            row[2] = v.clone();
        }
        rows.push(row);
    }
    print!("{}", table(&rows, 2));
    println!("\n{}", dim("--target-size <MB> is shorthand for -o mode=size -o target-size=<MB>."));
    Ok(0)
}

const COMPRESSIBLE: &[&str] = &[
    "jpg", "png", "webp", "avif", "gif", "pdf", "mp4", "mov", "mkv", "webm", "mp3", "m4a", "ogg", "opus", "wav", "flac",
];

/// `name-compressed.ext`, then `name-compressed (1).ext`, ... so nothing is overwritten.
fn unique(p: std::path::PathBuf) -> std::path::PathBuf {
    if !p.exists() {
        return p;
    }
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (1..).map(|i| p.with_file_name(format!("{stem} ({i}){ext}"))).find(|c| !c.exists()).unwrap_or(p)
}
