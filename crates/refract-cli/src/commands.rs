//! Informational subcommands: formats, route, info, doctor, tools, preset.

use anyhow::{Result, bail};
use refract_core::{Availability, Category, Engine, Format, OptionKind, OptionSpec, Options, format, tools};
use serde_json::json;
use std::collections::HashSet;
use std::io::{IsTerminal, Write};

use crate::UsageError;
use crate::cli::{FormatsArgs, InfoArgs, PresetCmd, PresetKindArg, RouteArgs, ToolsCmd};
use crate::presets::{self, Preset, PresetKind};
use crate::ui::{self, bold, cyan, dim, green, red, table, yellow};

fn usage(msg: impl Into<String>) -> anyhow::Error {
    UsageError(msg.into()).into()
}

fn fmt_arg(s: &str) -> Result<&'static Format> {
    format::get(s).ok_or_else(|| usage(format!("unknown format '{s}' (run `refract formats` to list known formats)")))
}

fn parse_category(s: &str) -> Result<Category> {
    let k = s.to_ascii_lowercase().replace([' ', '-', '_'], "");
    Category::ALL
        .into_iter()
        .find(|c| {
            let l = c.label().to_ascii_lowercase().replace(' ', "");
            l == k || (k == "3d" && *c == Category::Model3d) || format!("{c:?}").to_ascii_lowercase() == k
        })
        .ok_or_else(|| {
            let all: Vec<_> = Category::ALL.iter().map(|c| c.label().to_ascii_lowercase()).collect();
            usage(format!("unknown category '{s}' (one of: {})", all.join(", ")))
        })
}

// ───────────────────────────── formats ─────────────────────────────

pub fn formats(engine: &Engine, a: &FormatsArgs) -> Result<()> {
    let cat = a.category.as_deref().map(parse_category).transpose()?;
    match &a.format {
        Some(f) => formats_targets(engine, fmt_arg(f)?, cat, a.json),
        None => formats_all(engine, cat, a.json),
    }
}

fn formats_all(engine: &Engine, cat: Option<Category>, json: bool) -> Result<()> {
    let nodes: HashSet<_> = engine.graph().nodes().into_iter().collect();
    let groups: Vec<_> = format::by_category().into_iter().filter(|(c, _)| cat.is_none_or(|x| x == *c)).collect();
    if json {
        let v: Vec<_> = groups
            .iter()
            .flat_map(|(_, fs)| fs.iter())
            .map(|f| {
                json!({"id": f.id, "name": f.name, "category": f.category, "extensions": f.extensions,
                       "mime": f.mime, "convertible": nodes.contains(f.id)})
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(());
    }
    for (c, fs) in groups {
        println!("{}", bold(format!("{} ({})", c.label(), fs.len())));
        let rows: Vec<Vec<String>> = fs
            .iter()
            .map(|f| {
                let ok = nodes.contains(f.id);
                let id = if ok { cyan(f.id) } else { dim(f.id) };
                let exts = f.extensions.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" ");
                vec![id, f.name.to_string(), dim(exts)]
            })
            .collect();
        print!("{}", table(&rows, 2));
        println!();
    }
    println!("{}", dim("Dimmed formats have no conversion route yet."));
    Ok(())
}

fn formats_targets(engine: &Engine, from: &'static Format, cat: Option<Category>, json: bool) -> Result<()> {
    let targets: Vec<_> =
        engine.targets(from.id).into_iter().filter(|t| cat.is_none_or(|c| c == t.format.category)).collect();
    if json {
        let v: Vec<_> = targets
            .iter()
            .map(|t| {
                json!({"id": t.format.id, "name": t.format.name, "category": t.format.category,
                       "ready": t.ready(), "route": t.route.as_ref().map(refract_core::Route::describe),
                       "missing_tools": t.missing_tools})
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&v)?);
        return Ok(());
    }
    if targets.is_empty() {
        println!("{} ({}) has no known conversions.", from.id, from.name);
        return Ok(());
    }
    println!("{} → {} targets for {} ({})\n", bold(from.id), targets.len(), from.name, from.category.label());
    let width = ui::term_width();
    for c in Category::ALL {
        let items: Vec<_> = targets.iter().filter(|t| t.format.category == c).collect();
        if items.is_empty() {
            continue;
        }
        println!("{}", bold(c.label()));
        let toks: Vec<String> = items
            .iter()
            .map(|t| {
                if t.ready() {
                    green(t.format.id)
                } else {
                    yellow(format!("{} (needs {})", t.format.id, t.missing_tools.join(", ")))
                }
            })
            .collect();
        print!("{}", ui::wrap_items(&toks, 2, width));
    }
    if targets.iter().any(|t| !t.ready()) {
        println!("\n{}", dim("Yellow targets need a missing tool: see `refract doctor`."));
    }
    Ok(())
}

// ───────────────────────────── route ─────────────────────────────

fn kind_desc(k: &OptionKind) -> (String, String) {
    match k {
        OptionKind::Int { min, max, default } => (format!("int {min}..{max}"), default.to_string()),
        OptionKind::Float { min, max, default } => (format!("float {min}..{max}"), default.to_string()),
        OptionKind::Bool { default } => ("bool".into(), default.to_string()),
        OptionKind::Choice { values, default } => {
            (values.iter().map(|(v, _)| v.as_str()).collect::<Vec<_>>().join("|"), default.clone())
        }
        OptionKind::Text { default, placeholder } => {
            (if placeholder.is_empty() { "text".into() } else { format!("text e.g. {placeholder}") }, default.clone())
        }
    }
}

pub(crate) fn option_rows(specs: &[OptionSpec]) -> Vec<Vec<String>> {
    specs
        .iter()
        .map(|s| {
            let (ty, def) = kind_desc(&s.kind);
            let label = if s.advanced { format!("{} {}", s.help, dim("(advanced)")) } else { s.help.to_string() };
            vec![cyan(s.key), ty, if def.is_empty() { dim("-") } else { def }, label]
        })
        .collect()
}

pub fn route(engine: &Engine, a: &RouteArgs) -> Result<i32> {
    let from = fmt_arg(&a.from)?;
    let to = fmt_arg(&a.to)?;
    let (route, err) = match engine.route(from.id, to.id) {
        Ok(r) => (Some(r), None),
        Err(e @ refract_core::Error::ToolMissing { .. }) => {
            (engine.graph().shortest(from.id, to.id, &|_| true), Some(e))
        }
        Err(e) => (None, Some(e)),
    };
    let specs = route.as_ref().map_or_default(|r| engine.options_for(r));
    let alts = engine.alternatives(from.id, to.id);
    if a.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "from": from.id, "to": to.id, "route": route, "describe": route.as_ref().map(refract_core::Route::describe),
                "error": err.as_ref().map(std::string::ToString::to_string), "code": err.as_ref().map(refract_core::Error::code), "options": specs,
                "alternatives": alts.iter().map(refract_core::Route::describe).collect::<Vec<_>>(),
            }))?
        );
        return Ok(i32::from(route.is_none() || err.is_some()));
    }
    let Some(route) = route else {
        let e = err.expect("no route implies error");
        eprintln!("{} {e}", ui::err_label());
        eprintln!(
            "  {}",
            dim(format!("run `refract formats {}` to see what {} can be converted to", from.id, from.id))
        );
        return Ok(1);
    };
    println!("{}  {}", bold(route.describe()), dim(format!("(cost {})", route.cost)));
    let status = engine.status();
    let rows: Vec<Vec<String>> = route
        .steps
        .iter()
        .map(|s| {
            let avail = status.iter().find(|b| b.id == s.backend).map(|b| &b.availability);
            let st = match avail {
                Some(Availability::Missing { tool, .. }) => yellow(format!("missing {tool}")),
                _ => green("ready"),
            };
            let multi = if s.multi_output { dim(" (multiple files)") } else { String::new() };
            vec![s.backend.to_string(), format!("{} → {}{multi}", s.from, s.to), st]
        })
        .collect();
    println!();
    print!("{}", table(&rows, 2));
    if let Some(e) = &err {
        println!("\n{} {e}", yellow("!"));
    }
    if alts.len() > 1 {
        println!("\n{} {}", bold("Alternatives"), dim("(force one with -o via=<backend>)"));
        let rows: Vec<Vec<String>> = alts
            .iter()
            .map(|r| {
                let last = r.steps.last().map_or_default(|s| s.backend);
                vec![cyan(format!("via={last}")), r.describe(), dim(format!("cost {}", r.cost))]
            })
            .collect();
        print!("{}", table(&rows, 2));
    }
    println!();
    if specs.is_empty() {
        println!("{}", dim("No options for this conversion."));
    } else {
        println!("{} {}", bold("Options"), dim("(-o key=value; -o via=<backend> picks the engine)"));
        let mut rows = vec![vec![dim("key"), dim("type"), dim("default"), dim("description")]];
        rows.extend(option_rows(&specs));
        print!("{}", table(&rows, 2));
    }
    Ok(i32::from(err.is_some()))
}

/// `refract options <from> <to>`: just the option keys of a conversion.
pub fn options(engine: &Engine, a: &RouteArgs) -> Result<i32> {
    let from = fmt_arg(&a.from)?;
    let to = fmt_arg(&a.to)?;
    let route = match engine.route(from.id, to.id) {
        Ok(r) => Some(r),
        Err(refract_core::Error::ToolMissing { .. }) => engine.graph().shortest(from.id, to.id, &|_| true),
        Err(_) => None,
    };
    let Some(route) = route else {
        eprintln!("{} no route from {} to {} (see `refract formats {}`)", ui::err_label(), from.id, to.id, from.id);
        return Ok(1);
    };
    let specs = engine.options_for(&route);
    if a.json {
        println!("{}", serde_json::to_string_pretty(&json!({"from": from.id, "to": to.id, "options": specs}))?);
        return Ok(0);
    }
    println!("{}  {}", bold(route.describe()), dim("(use as -o key=value; -o via=<backend> picks the engine)"));
    if specs.is_empty() {
        println!("{}", dim("No options for this conversion."));
        return Ok(0);
    }
    println!();
    let mut rows = vec![vec![dim("key"), dim("type"), dim("default"), dim("description")]];
    rows.extend(option_rows(&specs));
    print!("{}", table(&rows, 2));
    Ok(0)
}

// ───────────────────────────── info ─────────────────────────────

pub fn info(engine: &Engine, a: &InfoArgs) -> Result<i32> {
    let meta = match std::fs::metadata(&a.file) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{} {}: {e}", ui::err_label(), a.file.display());
            return Ok(1);
        }
    };
    let fmt = match refract_core::detect::detect(&a.file) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("{} {e}", ui::err_label());
            return Ok(1);
        }
    };
    let targets = engine.targets(fmt.id);
    let ready = targets.iter().filter(|t| t.ready()).count();
    if a.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "path": a.file, "size": meta.len(), "format": fmt.id, "name": fmt.name, "category": fmt.category,
                "mime": fmt.mime, "targets": targets.len(), "targets_ready": ready,
            }))?
        );
        return Ok(0);
    }
    let rows = vec![
        vec![dim("file"), a.file.display().to_string()],
        vec![dim("format"), format!("{} ({})", bold(fmt.id), fmt.name)],
        vec![dim("category"), fmt.category.label().to_string()],
        vec![dim("mime"), fmt.mime.to_string()],
        vec![dim("size"), format!("{} ({} bytes)", ui::human_size(meta.len()), meta.len())],
        vec![dim("targets"), format!("{} reachable, {} ready now", targets.len(), ready)],
    ];
    print!("{}", table(&rows, 0));
    println!("\n{}", dim(format!("See `refract formats {}` for the list.", fmt.id)));
    Ok(0)
}

// ───────────────────────────── doctor / tools ─────────────────────────────

fn tool_rows() -> Vec<Vec<String>> {
    tools::TOOLS
        .iter()
        .map(|t| match tools::find(t.key) {
            Some(p) => {
                let mut v = tools::version(t.key).unwrap_or_default();
                if t.key == "whisper" {
                    let m = refract_external::whisper::installed_models();
                    v = if m.is_empty() {
                        "no models (refract tools install whisper --model base)".into()
                    } else {
                        format!("models: {}", m.join(", "))
                    };
                }
                vec![green("✓"), t.key.to_string(), t.name.to_string(), p.display().to_string(), dim(v)]
            }
            None => vec![red("✗"), t.key.to_string(), t.name.to_string(), yellow("not found"), dim(t.unlocks)],
        })
        .collect()
}

pub fn doctor(engine: &Engine, json: bool) -> Result<()> {
    let status = engine.status();
    let pairs = engine.graph().direct_pairs();
    let nodes = engine.graph().nodes().len();
    let total = format::all().len();
    if json {
        let tools_json: Vec<_> = tools::TOOLS
            .iter()
            .map(
                |t| json!({"key": t.key, "name": t.name, "path": tools::find(t.key), "version": tools::version(t.key)}),
            )
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "backends": status, "tools": tools_json, "formats": total, "convertible_formats": nodes, "direct_pairs": pairs,
            }))?
        );
        return Ok(());
    }
    println!("{}", bold("Backends"));
    let rows: Vec<Vec<String>> = status
        .iter()
        .map(|b| {
            let (mark, txt) = match &b.availability {
                Availability::Ready => (green("✓"), green("ready")),
                Availability::Missing { tool, hint } => {
                    (red("✗"), yellow(format!("missing {tool}")) + &dim(format!(" – {hint}")))
                }
            };
            vec![mark, b.id.to_string(), b.name.to_string(), dim(format!("{} edges", b.edges)), txt]
        })
        .collect();
    print!("{}", table(&rows, 2));
    println!("\n{}", bold("External tools"));
    print!("{}", table(&tool_rows(), 2));
    println!("\n{} formats known, {} convertible, {} direct conversion pairs", bold(total), bold(nodes), bold(pairs));
    Ok(())
}

pub fn tools_cmd(c: &ToolsCmd) -> Result<i32> {
    match c {
        ToolsCmd::List(j) => {
            if j.json {
                let v: Vec<_> = tools::TOOLS
                    .iter()
                    .map(|t| json!({"key": t.key, "name": t.name, "path": tools::find(t.key), "version": tools::version(t.key),
                                    "homepage": t.homepage, "winget_id": t.winget_id, "brew": t.brew.map(tools::BrewPackage::name), "unlocks": t.unlocks,
                                    "models": (t.key == "whisper").then(refract_external::whisper::installed_models)}))
                    .collect();
                println!("{}", serde_json::to_string_pretty(&v)?);
            } else {
                print!("{}", table(&tool_rows(), 0));
            }
            Ok(0)
        }
        ToolsCmd::Update { key } => {
            let keys: Vec<&str> = match key.as_str() {
                "all" | "yt-dlp" => vec!["yt-dlp"],
                other => {
                    return Err(usage(format!(
                        "can only update yt-dlp (got '{other}'); use `refract tools install` for others"
                    )));
                }
            };
            let mut code = 0;
            for _ in keys {
                println!("Updating yt-dlp…");
                match refract_external::update::update_ytdlp(&refract_core::CancelToken::new()) {
                    Ok(msg) => println!("{} {msg}", green("✓")),
                    Err(e) => {
                        eprintln!("{} {e}", ui::err_label());
                        code = 1;
                    }
                }
            }
            Ok(code)
        }
        ToolsCmd::Install { key, yes, model } => {
            let Some(t) = tools::info(key) else {
                let keys: Vec<_> = tools::TOOLS.iter().map(|t| t.key).collect();
                return Err(usage(format!("unknown tool '{key}' (known: {})", keys.join(", "))));
            };
            if let Some(m) = model {
                if key != "whisper" {
                    return Err(usage("--model only applies to `whisper`"));
                }
                return install_whisper_model_cmd(m);
            }
            if let Some(p) = tools::find(key) {
                println!("{} is already installed at {}", t.name, p.display());
                return Ok(0);
            }
            if !yes {
                print!("Install {} ({})? [y/N] ", bold(t.name), dim(t.unlocks));
                std::io::stdout().flush()?;
                let mut line = String::new();
                std::io::stdin().read_line(&mut line)?;
                if !matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
                    println!("Cancelled.");
                    return Ok(1);
                }
            }
            if key == "bg-model" {
                return run_bg_model_install();
            }
            match crate::install::install_tool(key) {
                Ok(msg) => {
                    println!("{} {msg}", green("✓"));
                    Ok(0)
                }
                Err(e) => {
                    eprintln!("{} {e}", ui::err_label());
                    Ok(1)
                }
            }
        }
    }
}

fn run_bg_model_install() -> Result<i32> {
    let mut last = -1i32;
    let mut show = |f: f32| {
        let pct = (f * 100.0) as i32;
        if pct / 5 != last / 5 && std::io::stderr().is_terminal() {
            eprint!("\r  downloading {pct:>3}%");
            last = pct;
        }
    };
    let res = refract_external::install::install_bg_model(&mut show);
    if last >= 0 {
        eprintln!();
    }
    match res {
        Ok(msg) => {
            println!("{} {msg}", green("✓"));
            Ok(0)
        }
        Err(e) => {
            eprintln!("{} {e}", ui::err_label());
            Ok(1)
        }
    }
}

/// `refract tools install whisper --model small`: installs whisper first when it is missing.
fn install_whisper_model_cmd(model: &str) -> Result<i32> {
    use refract_external::install;
    let mut last = -1i32;
    let mut show = |f: f32| {
        let pct = (f * 100.0) as i32;
        if pct / 5 != last / 5 && std::io::stderr().is_terminal() {
            eprint!("\r  downloading {pct:>3}%");
            last = pct;
        }
    };
    let res = if tools::find("whisper").is_none() {
        install::install_whisper(&mut show).and_then(|a| {
            if model == refract_external::whisper::DEFAULT_MODEL {
                Ok(a)
            } else {
                install::install_whisper_model(model, &mut show)
            }
        })
    } else {
        install::install_whisper_model(model, &mut show)
    };
    if last >= 0 {
        eprintln!();
    }
    match res {
        Ok(msg) => {
            println!("{} {msg}", green("✓"));
            Ok(0)
        }
        Err(e) => {
            eprintln!("{} {e}", ui::err_label());
            Ok(1)
        }
    }
}

// ───────────────────────────── preset ─────────────────────────────

pub fn preset_cmd(c: &PresetCmd, engine: &Engine) -> Result<i32> {
    let _ = engine;
    match c {
        PresetCmd::Save { name, kind, options, to, level } => {
            if name.trim().is_empty() {
                return Err(usage("preset name must not be empty"));
            }
            let mut o = Options::new();
            for kv in options {
                o.parse_kv(kv).map_err(|e| usage(e.to_string()))?;
            }
            let kind = match kind {
                PresetKindArg::Convert => PresetKind::Convert,
                PresetKindArg::Compress => PresetKind::Compress,
            };
            if kind == PresetKind::Convert && level.is_some() {
                return Err(usage("--level only applies to compress presets (--kind compress)"));
            }
            if kind == PresetKind::Compress && to.is_some() {
                return Err(usage("--to only applies to convert presets"));
            }
            let to = match to {
                Some(t) => Some(fmt_arg(t)?.id.to_string()),
                None => None,
            };
            if to.is_none() && level.is_none() && o.is_empty() {
                return Err(usage("nothing to save: give --to, --level and/or -o key=value"));
            }
            let mut all = presets::load()?;
            let existed = all.insert(name.clone(), Preset { kind, to, level: *level, options: o }).is_some();
            presets::save_all(&all)?;
            println!(
                "{} {} preset '{}' {}",
                green("✓"),
                kind.as_str(),
                name,
                if existed { "updated" } else { "saved" }
            );
            Ok(0)
        }
        PresetCmd::List => {
            let all = presets::load()?;
            if all.is_empty() {
                println!(
                    "{}",
                    dim(
                        "No presets saved. Create one with `refract preset save <name> --to <fmt> -o key=value` (or `--kind compress --level N`)."
                    )
                );
                return Ok(0);
            }
            let rows: Vec<Vec<String>> = all
                .iter()
                .map(|(n, p)| {
                    let opts = p.options.0.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ");
                    let head = match (p.kind, &p.to, p.level) {
                        (PresetKind::Compress, _, Some(l)) => format!("--level {l}"),
                        (_, Some(t), _) => format!("--to {t}"),
                        _ => String::new(),
                    };
                    vec![cyan(n), dim(p.kind.as_str()), head, opts]
                })
                .collect();
            print!("{}", table(&rows, 0));
            Ok(0)
        }
        PresetCmd::Rm { name } => {
            let mut all = presets::load()?;
            if all.remove(name).is_none() {
                bail!("no preset named '{name}'");
            }
            presets::save_all(&all)?;
            println!("{} preset '{}' removed", green("✓"), name);
            Ok(0)
        }
    }
}
