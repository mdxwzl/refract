//! `refract compress <files>`: same-format compression with a level and advanced options.

use anyhow::Result;
use refract_compress::{Params, compress_noted, default_output, plan};
use refract_core::{CancelToken, Ctx, Engine, Error, format};

use crate::UsageError;
use crate::cli::CompressArgs;
use crate::ui;

/// Returns the process exit code (0 all ok, 1 some failed, 130 cancelled).
pub fn run(engine: &Engine, args: &CompressArgs, cancel: &CancelToken) -> Result<i32> {
    let mut params = Params { level: args.level, ..Default::default() };
    for kv in &args.options {
        let (k, v) = kv.split_once('=').ok_or_else(|| UsageError(format!("expected key=value, got '{kv}'")))?;
        params.opts.insert(k.trim().to_string(), v.trim().to_string());
    }
    let _ = engine;
    let mut failed = 0;
    for input in &args.files {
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
        let output = unique(default_output(input, args.out.as_deref(), Some(&ext)));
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

/// `name-compressed.ext`, then `name-compressed (1).ext`, ... so nothing is overwritten.
fn unique(p: std::path::PathBuf) -> std::path::PathBuf {
    if !p.exists() {
        return p;
    }
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (1..).map(|i| p.with_file_name(format!("{stem} ({i}){ext}"))).find(|c| !c.exists()).unwrap_or(p)
}
