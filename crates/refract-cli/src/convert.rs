//! `refract convert`: input expansion, output planning, parallel execution, reporting.

use anyhow::Result;
use indicatif::{MultiProgress, ProgressBar, ProgressDrawTarget, ProgressStyle};
use rayon::prelude::*;
use refract_core::{CancelToken, ConvertReport, ConvertRequest, Engine, Error, Format, Options, format};
use serde_json::json;
use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use walkdir::WalkDir;

use crate::UsageError;
use crate::cli::ConvertArgs;
use crate::presets;
use crate::ui::{self, dim, green, red, yellow};

// ───────────────────────────── results ─────────────────────────────

#[derive(Debug, Clone)]
pub struct Failure {
    pub message: String,
    pub code: &'static str,
    pub hint: Option<String>,
    pub tool_missing: bool,
}

impl Failure {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { message: message.into(), code, hint: None, tool_missing: false }
    }

    pub fn from_error(e: &Error) -> Self {
        let hint = match e {
            Error::NoRoute { from, .. } => {
                Some(format!("run `refract formats {from}` to see what it can be converted to"))
            }
            Error::UnknownFormat(_) => Some("run `refract formats` to list known formats".to_string()),
            Error::UndetectedFormat(_) => Some("pass the source format explicitly with --from <fmt>".to_string()),
            Error::ToolMissing { tool, .. } => refract_core::tools::info(tool)
                .filter(|t| refract_external::install::can_install(t.key))
                .map(|t| format!("or run `refract tools install {}`", t.key)),
            Error::OutputExists(_) => {
                Some("use --overwrite to replace it, or omit it to pick a unique name".to_string())
            }
            Error::InvalidOption { .. } => {
                Some("run `refract route <from> <to>` to see the available options".to_string())
            }
            _ => None,
        };
        Self { message: e.to_string(), code: e.code(), hint, tool_missing: matches!(e, Error::ToolMissing { .. }) }
    }
}

#[derive(Debug)]
pub enum Status {
    Done(ConvertReport),
    Planned { output: PathBuf, route: Option<String> },
    Skipped { output: PathBuf },
    Failed(Failure),
    Cancelled,
}

#[derive(Debug)]
pub struct JobResult {
    pub input: String,
    pub status: Status,
}

impl JobResult {
    pub fn to_json(&self) -> serde_json::Value {
        match &self.status {
            Status::Done(r) => {
                let mut v = serde_json::to_value(r).unwrap_or_default();
                v["status"] = json!("ok");
                v
            }
            Status::Planned { output, route } => {
                json!({"input": self.input, "status": "planned", "output": output, "route": route})
            }
            Status::Skipped { output } => {
                json!({"input": self.input, "status": "skipped", "output": output, "reason": "output exists"})
            }
            Status::Failed(f) => json!({"input": self.input, "status": "error", "error": f.message, "code": f.code}),
            Status::Cancelled => {
                json!({"input": self.input, "status": "error", "error": "cancelled", "code": "cancelled"})
            }
        }
    }
}

#[derive(Debug, Default)]
pub struct Summary {
    pub results: Vec<JobResult>,
    pub converted: usize,
    pub planned: usize,
    pub failed: usize,
    pub skipped: usize,
    pub cancelled: bool,
    pub only_tool_missing: bool,
    pub elapsed: Duration,
}

impl Summary {
    /// 0 ok, 1 some failed, 3 every failure was a missing tool, 130 cancelled.
    pub fn exit_code(&self) -> i32 {
        if self.cancelled {
            130
        } else if self.failed > 0 {
            if self.only_tool_missing { 3 } else { 1 }
        } else {
            0
        }
    }
}

// ───────────────────────────── planning ─────────────────────────────

enum State {
    Run,
    Skip,
    Fail(Failure),
}

struct Job {
    display: String,
    input: PathBuf,
    /// Directory of the input relative to the walked root (for `--out DIR` structure).
    rel_dir: PathBuf,
    output: PathBuf,
    state: State,
}

fn has_glob_chars(s: &str) -> bool {
    s.contains(['*', '?', '['])
}

fn looks_like_dir(s: &str) -> bool {
    s.ends_with('/') || s.ends_with('\\')
}

fn usage(msg: impl Into<String>) -> anyhow::Error {
    UsageError(msg.into()).into()
}

fn lookup_format(s: &str) -> Result<&'static Format> {
    format::get(s).ok_or_else(|| usage(format!("unknown format '{s}' (run `refract formats` to list known formats)")))
}

struct Found {
    path: PathBuf,
    rel_dir: PathBuf,
}

fn add_path(p: &Path, args: &ConvertArgs, to: &Format, found: &mut Vec<Found>) {
    if p.is_dir() {
        let depth = if args.recursive { usize::MAX } else { 1 };
        for e in WalkDir::new(p)
            .min_depth(1)
            .max_depth(depth)
            .sort_by_file_name()
            .into_iter()
            .filter_map(std::result::Result::ok)
        {
            if !e.file_type().is_file() {
                continue;
            }
            let name = e.file_name().to_string_lossy();
            if name.starts_with(".refract-") {
                continue;
            }
            match format::from_path(e.path()) {
                Some(f) if f.id != to.id => {}
                _ => continue,
            }
            let rel = e.path().parent().and_then(|d| d.strip_prefix(p).ok()).unwrap_or(Path::new("")).to_path_buf();
            found.push(Found { path: e.path().to_path_buf(), rel_dir: rel });
        }
    } else {
        found.push(Found { path: p.to_path_buf(), rel_dir: PathBuf::new() });
    }
}

fn numbered(path: &Path, to: &Format, n: usize) -> PathBuf {
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("output");
    let lower = name.to_ascii_lowercase();
    let ext = to
        .extensions
        .iter()
        .filter(|e| lower.ends_with(&format!(".{e}")) && name.len() > e.len() + 1)
        .max_by_key(|e| e.len());
    let (stem, ext) = match ext {
        Some(e) => (&name[..name.len() - e.len() - 1], Some(&name[name.len() - e.len()..])),
        None => match name.rsplit_once('.') {
            Some((s, e)) => (s, Some(e)),
            None => (name, None),
        },
    };
    path.with_file_name(match ext {
        Some(e) => format!("{stem} ({n}).{e}"),
        None => format!("{stem} ({n})"),
    })
}

fn claim_key(p: &Path) -> String {
    p.to_string_lossy().to_ascii_lowercase()
}

struct Ctx<'a> {
    engine: &'a Engine,
    args: &'a ConvertArgs,
    to: &'static Format,
    from: Option<&'static Format>,
    options: Options,
    jobs_n: usize,
    to_stdout: bool,
}

// ───────────────────────────── reporter ─────────────────────────────

struct Reporter {
    mp: Option<MultiProgress>,
    overall: Option<ProgressBar>,
    json: bool,
    quiet: bool,
    /// Human text goes to stderr when stdout carries file data.
    to_stderr: bool,
}

impl Reporter {
    fn new(show_bars: bool, args: &ConvertArgs, total: usize, to_stderr: bool) -> Self {
        let (mp, overall) = if show_bars {
            let mp = MultiProgress::with_draw_target(ProgressDrawTarget::stderr_with_hz(15));
            let overall = mp.add(ProgressBar::new(total as u64));
            overall.set_style(
                ProgressStyle::with_template("{prefix:.bold} [{bar:30.cyan/blue}] {pos}/{len}  {elapsed}")
                    .unwrap_or_else(|_| ProgressStyle::default_bar())
                    .progress_chars("=> "),
            );
            overall.set_prefix("total");
            (Some(mp), Some(overall))
        } else {
            (None, None)
        };
        Self { mp, overall, json: args.json, quiet: args.quiet, to_stderr }
    }

    fn println(&self, s: String) {
        match &self.mp {
            Some(mp) => {
                let _ = mp.println(s);
            }
            None if self.to_stderr => eprintln!("{s}"),
            None => println!("{s}"),
        }
    }

    fn start(&self, name: &str) -> ProgressBar {
        match (&self.mp, &self.overall) {
            (Some(mp), Some(overall)) => {
                let bar = mp.insert_before(overall, ProgressBar::new(1000));
                bar.set_style(
                    ProgressStyle::with_template("{spinner:.cyan} {msg:<28.dim} [{bar:30.green/white}] {percent:>3}%")
                        .unwrap_or_else(|_| ProgressStyle::default_bar())
                        .progress_chars("=> "),
                );
                bar.set_message(name.to_string());
                bar.enable_steady_tick(Duration::from_millis(120));
                bar
            }
            _ => ProgressBar::hidden(),
        }
    }

    fn done(&self, bar: &ProgressBar) {
        bar.finish_and_clear();
        if let Some(o) = &self.overall {
            o.inc(1);
        }
    }

    fn emit(&self, r: &JobResult) {
        if self.json {
            println!("{}", r.to_json());
            return;
        }
        match &r.status {
            Status::Done(rep) if !self.quiet => {
                let out = match rep.outputs.as_slice() {
                    [one] => one.display().to_string(),
                    many => format!(
                        "{} files in {}",
                        many.len(),
                        many.first().and_then(|p| p.parent()).map_or_default(|p| p.display().to_string())
                    ),
                };
                let route =
                    if rep.route.steps.len() > 1 { format!("  {}", dim(rep.route.describe())) } else { String::new() };
                self.println(format!(
                    "{} {} → {}  {}{}",
                    green("✓"),
                    r.input,
                    out,
                    dim(ui::secs(Duration::from_millis(rep.elapsed_ms as u64))),
                    route
                ));
            }
            Status::Planned { output, route } if !self.quiet => {
                self.println(format!(
                    "{} {} → {}{}",
                    dim("·"),
                    r.input,
                    output.display(),
                    route.as_ref().map_or_default(|r| format!("  {}", dim(r)))
                ));
            }
            Status::Skipped { output } if !self.quiet => {
                self.println(format!("{} {} skipped ({} exists)", yellow("-"), r.input, output.display()));
            }
            Status::Failed(f) => {
                let mut s = format!("{} {}: {}", red("✗"), r.input, f.message);
                if let Some(h) = &f.hint {
                    s.push_str(&format!("\n    {}", dim(h)));
                }
                match &self.mp {
                    Some(_) => self.println(s),
                    None => eprintln!("{s}"),
                }
            }
            _ => {}
        }
    }
}

// ───────────────────────────── main entry ─────────────────────────────

pub fn default_jobs() -> usize {
    std::thread::available_parallelism().map_or(2, std::num::NonZero::get).min(8)
}

pub fn run_convert(engine: &Engine, args: &ConvertArgs, cancel: &CancelToken) -> Result<Summary> {
    let started = Instant::now();
    let mut args = args.clone();

    // preset: options under explicit -o, `to` as a default.
    let mut options = Options::new();
    let mut preset_to = None;
    if let Some(name) = &args.preset {
        let p = presets::get_kind(name, presets::PresetKind::Convert).map_err(|e| usage(e.to_string()))?;
        options = p.options.clone();
        preset_to = p.to;
    }
    let mut explicit = Options::new();
    for kv in &args.options {
        explicit.parse_kv(kv).map_err(|e| usage(e.to_string()))?;
    }
    options = options.merged(&explicit);

    // `refract a.heic a.jpg`
    if args.to.is_none() && args.out.is_none() && args.inputs.len() == 2 {
        let second = args.inputs[1].clone();
        if second != "-"
            && !has_glob_chars(&second)
            && !Path::new(&second).exists()
            && format::from_path(Path::new(&second)).is_some()
        {
            args.out = Some(second);
            args.inputs.truncate(1);
        }
    }

    let out_is_stdout = args.out.as_deref() == Some("-");
    let stdin_mode = args.inputs.iter().any(|i| i == "-");
    if stdin_mode && args.inputs.len() != 1 {
        return Err(usage("`-` (stdin) cannot be combined with other inputs"));
    }
    let to_stdout = out_is_stdout || (stdin_mode && args.out.is_none());
    if to_stdout && args.inputs.len() != 1 {
        return Err(usage("--out - (stdout) needs exactly one input"));
    }
    if to_stdout && args.json {
        return Err(usage("--json cannot be combined with output to stdout"));
    }

    let from = args.from.as_deref().map(lookup_format).transpose()?;
    if stdin_mode && from.is_none() {
        return Err(usage("reading from stdin requires --from <fmt>"));
    }

    // Is --out an output *file*?
    let out_path = args.out.as_deref().filter(|o| *o != "-").map(PathBuf::from);
    let out_file_candidate = out_path.as_ref().is_some_and(|p| {
        let s = p.to_string_lossy();
        !p.is_dir() && !looks_like_dir(&s) && format::from_path(p).is_some()
    });

    let to_fmt = match (args.to.as_deref().or(preset_to.as_deref()), &out_path) {
        (Some(t), _) => lookup_format(t)?,
        (None, Some(p)) if out_file_candidate => format::from_path(p).expect("checked"),
        _ => {
            return Err(usage(
                "no target format: use --to <fmt> (or --preset, or give an output file name). \
                 Run `refract formats` to list formats.",
            ));
        }
    };

    let tmp = tempfile::Builder::new().prefix("refract-io-").tempdir()?;
    let mut found: Vec<Found> = Vec::new();
    let mut pre_failures: Vec<(String, Failure)> = Vec::new();

    if stdin_mode {
        let from = from.expect("checked");
        let path = tmp.path().join(format!("stdin.{}", from.primary_ext()));
        let mut buf = Vec::new();
        std::io::stdin().lock().read_to_end(&mut buf)?;
        std::fs::write(&path, buf)?;
        found.push(Found { path, rel_dir: PathBuf::new() });
    } else {
        for inp in &args.inputs {
            let p = Path::new(inp);
            if p.exists() {
                add_path(p, &args, to_fmt, &mut found);
            } else if has_glob_chars(inp) {
                let before = found.len();
                match glob::glob(inp) {
                    Ok(paths) => {
                        for m in paths.filter_map(std::result::Result::ok) {
                            add_path(&m, &args, to_fmt, &mut found);
                        }
                    }
                    Err(e) => return Err(usage(format!("bad glob pattern '{inp}': {e}"))),
                }
                if found.len() == before {
                    pre_failures.push((inp.clone(), Failure::new("not_found", "no files match this pattern")));
                }
            } else {
                pre_failures.push((inp.clone(), Failure::new("not_found", "no such file or directory")));
            }
        }
    }
    if found.is_empty() && pre_failures.is_empty() {
        return Err(usage("no input files found (use --recursive to descend into directories)"));
    }

    let (out_file, out_dir) = match &out_path {
        Some(p) if out_file_candidate => {
            if found.len() > 1 {
                return Err(usage(format!(
                    "'{}' looks like a file name but there are {} inputs; use a directory for --out",
                    p.display(),
                    found.len()
                )));
            }
            (Some(p.clone()), None)
        }
        Some(p) => (None, Some(p.clone())),
        None if to_stdout => (Some(tmp.path().join(format!("stdout.{}", to_fmt.primary_ext()))), None),
        None => (None, None),
    };

    // Plan outputs, never colliding with existing files or each other.
    let mut claimed: HashSet<String> = HashSet::new();
    let mut jobs: Vec<Job> = Vec::new();
    let pattern = args.name.as_deref().map_or("", str::trim);
    for (idx, f) in found.iter().enumerate() {
        let display = if stdin_mode { "<stdin>".to_string() } else { f.path.display().to_string() };
        let wanted = match &out_file {
            Some(p) => p.clone(),
            None => {
                let dir = out_dir
                    .as_ref()
                    .map(|d| if f.rel_dir.as_os_str().is_empty() { d.clone() } else { d.join(&f.rel_dir) });
                if pattern.is_empty() {
                    refract_core::default_output(&f.path, to_fmt, dir.as_deref())
                } else {
                    named_output(&f.path, to_fmt.primary_ext(), dir.as_deref(), pattern, args.name_offset + idx + 1)
                }
            }
        };
        let mut state = State::Run;
        let mut output = wanted.clone();
        let same_as_input = |p: &Path| claim_key(p) == claim_key(&f.path);
        if args.skip_existing && wanted.exists() && !same_as_input(&wanted) {
            state = State::Skip;
        } else if !to_stdout {
            let mut n = 0;
            let mut cand = wanted.clone();
            loop {
                let taken =
                    claimed.contains(&claim_key(&cand)) || same_as_input(&cand) || (!args.overwrite && cand.exists());
                if !taken {
                    break;
                }
                n += 1;
                cand = numbered(&wanted, to_fmt, n);
            }
            output = cand;
        }
        claimed.insert(claim_key(&output));
        jobs.push(Job { display, input: f.path.clone(), rel_dir: f.rel_dir.clone(), output, state });
    }
    for (name, fail) in pre_failures {
        jobs.push(Job {
            display: name,
            input: PathBuf::new(),
            rel_dir: PathBuf::new(),
            output: PathBuf::new(),
            state: State::Fail(fail),
        });
    }

    let ctx = Ctx { engine, args: &args, to: to_fmt, from, options, jobs_n: jobs.len(), to_stdout };
    let show_bars = !args.quiet && !args.json && !args.dry_run && console::Term::stderr().is_term() && ctx.jobs_n > 0;
    let reporter = Reporter::new(show_bars, &args, ctx.jobs_n, to_stdout);
    let threads = args.jobs.unwrap_or_else(default_jobs).clamp(1, 64);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build()?;
    let started_count = AtomicUsize::new(0);

    let results: Vec<JobResult> = pool.install(|| {
        jobs.par_iter()
            .map(|job| {
                let r = run_job(&ctx, job, &reporter, cancel);
                started_count.fetch_add(1, Ordering::Relaxed);
                reporter.emit(&r);
                r
            })
            .collect()
    });
    if let Some(o) = &reporter.overall {
        o.finish_and_clear();
    }

    // stdout streaming
    if to_stdout && let Some(JobResult { status: Status::Done(rep), .. }) = results.first() {
        {
            match rep.outputs.as_slice() {
                [one] => {
                    let mut f = std::fs::File::open(one)?;
                    let mut so = std::io::stdout().lock();
                    std::io::copy(&mut f, &mut so)?;
                    so.flush()?;
                }
                _ => {
                    return Err(usage("this conversion produces several files and cannot be written to stdout"));
                }
            }
        }
    }

    let mut s = Summary { elapsed: started.elapsed(), cancelled: cancel.is_cancelled(), ..Default::default() };
    let mut tool_missing = 0;
    for r in &results {
        match &r.status {
            Status::Done(_) => s.converted += 1,
            Status::Planned { .. } => s.planned += 1,
            Status::Skipped { .. } => s.skipped += 1,
            Status::Failed(f) => {
                s.failed += 1;
                tool_missing += usize::from(f.tool_missing);
            }
            Status::Cancelled => {}
        }
    }
    s.only_tool_missing = s.failed > 0 && tool_missing == s.failed;
    s.results = results;
    print_summary(&s, &args, to_stdout);
    Ok(s)
}

fn print_summary(s: &Summary, args: &ConvertArgs, to_stderr: bool) {
    if args.json || (args.quiet && s.failed == 0) {
        return;
    }
    let mut parts = Vec::new();
    if args.dry_run {
        parts.push(format!("{} planned", s.planned));
    } else {
        parts.push(green(format!("✓ {} converted", s.converted)));
    }
    if s.failed > 0 {
        parts.push(red(format!("✗ {} failed", s.failed)));
    }
    if s.skipped > 0 {
        parts.push(yellow(format!("{} skipped", s.skipped)));
    }
    if s.cancelled {
        parts.push(yellow("cancelled"));
    }
    let line = format!("{} {}", parts.join(", "), dim(format!("({})", ui::secs(s.elapsed))));
    if to_stderr || args.quiet {
        eprintln!("{line}");
    } else {
        println!("{line}");
    }
}

fn run_job(ctx: &Ctx, job: &Job, rep: &Reporter, cancel: &CancelToken) -> JobResult {
    let input = job.display.clone();
    let mk = |status| JobResult { input: input.clone(), status };
    match &job.state {
        State::Fail(f) => return mk(Status::Failed(f.clone())),
        State::Skip => return mk(Status::Skipped { output: job.output.clone() }),
        State::Run => {}
    }
    if cancel.is_cancelled() {
        return mk(Status::Cancelled);
    }
    let _ = (&job.rel_dir, ctx.to_stdout);

    if ctx.args.dry_run {
        let route = detect_from(ctx, &job.input)
            .and_then(|f| ctx.engine.route_via(f.id, ctx.to.id, ctx.options.str(refract_core::VIA_OPTION)))
            .map(|r| r.describe());
        return match route {
            Ok(r) => mk(Status::Planned { output: job.output.clone(), route: Some(r) }),
            Err(e) => mk(Status::Failed(Failure::from_error(&e))),
        };
    }

    let bar = rep.start(&input);
    let req = ConvertRequest {
        input: job.input.clone(),
        output: job.output.clone(),
        from: ctx.from.map(|f| f.id),
        to: ctx.to.id,
        options: ctx.options.clone(),
        overwrite: ctx.args.overwrite,
    };
    let b2 = bar.clone();
    let res = ctx.engine.convert(&req, &move |f| b2.set_position((f.clamp(0.0, 1.0) * 1000.0) as u64), cancel);
    rep.done(&bar);
    match res {
        Ok(mut r) => {
            r.input = if ctx.from.is_some() && job.display == "<stdin>" {
                PathBuf::from("<stdin>")
            } else {
                PathBuf::from(&job.display)
            };
            mk(Status::Done(r))
        }
        Err(Error::Cancelled) => mk(Status::Cancelled),
        Err(e) => mk(Status::Failed(Failure::from_error(&e))),
    }
}

fn detect_from(ctx: &Ctx, input: &Path) -> refract_core::Result<&'static Format> {
    match ctx.from {
        Some(f) => Ok(f),
        None => refract_core::detect::detect(input),
    }
}

/// Output path from a `--name` pattern (`{name}`, `{n}`, `{date}`, ...).
pub fn named_output(input: &Path, ext: &str, dir: Option<&Path>, pattern: &str, n: usize) -> PathBuf {
    use refract_core::naming::{self, NameParts};
    let (width, height) = if naming::uses_dimensions(pattern) {
        refract_external::video_tools::media_dimensions(input).map_or((None, None), |(w, h)| (Some(w), Some(h)))
    } else {
        (None, None)
    };
    let parts = NameParts { input, n, format: ext, width, height };
    naming::named_output(input, ext, dir, pattern, &parts)
}
