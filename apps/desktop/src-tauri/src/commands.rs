use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use base64::Engine as _;
use refract_core::{ConvertRequest, Error, Format, OptionSpec, Options, default_output, format, tools};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::jobs::Pool;
use crate::{AppState, SharedEngine};

type CmdResult<T> = Result<T, String>;

fn join_err(e: tauri::Error) -> String {
    e.to_string()
}

// ---------------------------------------------------------------- formats

#[derive(Serialize)]
pub struct CategoryGroup {
    id: refract_core::Category,
    label: &'static str,
    formats: Vec<&'static Format>,
}

#[tauri::command]
pub fn list_formats() -> Vec<CategoryGroup> {
    format::by_category().into_iter().map(|(c, formats)| CategoryGroup { id: c, label: c.label(), formats }).collect()
}

/// Like `list_formats`, without the formats Refract can only read.
#[tauri::command]
pub fn output_formats(state: State<'_, AppState>) -> Vec<CategoryGroup> {
    let outputs = state.engine.read().unwrap().output_formats();
    let mut groups = list_formats();
    for g in &mut groups {
        g.formats.retain(|f| outputs.contains(f.id));
    }
    groups.retain(|g| !g.formats.is_empty());
    groups
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatRef {
    id: &'static str,
    name: &'static str,
    category: refract_core::Category,
}

impl From<&'static Format> for FormatRef {
    fn from(f: &'static Format) -> Self {
        Self { id: f.id, name: f.name, category: f.category }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inspected {
    path: String,
    name: String,
    size: u64,
    format: Option<FormatRef>,
    error: Option<String>,
}

fn is_hidden(path: &Path) -> bool {
    let dot = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'));
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if let Ok(m) = std::fs::metadata(path)
            && m.file_attributes() & 0x2 != 0
        {
            return true;
        }
    }
    dot
}

fn walk(path: &Path, depth: usize, top: bool, out: &mut Vec<PathBuf>) {
    if !top && is_hidden(path) {
        return;
    }
    if path.is_dir() {
        if depth > 32 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(path) else { return };
        let mut kids: Vec<PathBuf> = rd.filter_map(std::result::Result::ok).map(|e| e.path()).collect();
        kids.sort();
        for k in kids {
            walk(&k, depth + 1, false, out);
        }
    } else {
        out.push(path.to_path_buf());
    }
}

#[tauri::command]
pub async fn inspect_files(paths: Vec<String>) -> CmdResult<Vec<Inspected>> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut files = Vec::new();
        for p in &paths {
            walk(Path::new(p), 0, true, &mut files);
        }
        let mut seen = HashSet::new();
        files
            .into_iter()
            .filter(|f| seen.insert(f.clone()))
            .map(|f| {
                let size = std::fs::metadata(&f).map_or(0, |m| m.len());
                let (format, error) = match refract_core::detect::detect(&f) {
                    Ok(fmt) => (Some(fmt.into()), None),
                    Err(e) => (None, Some(e.to_string())),
                };
                Inspected {
                    name: f.file_name().map_or_default(|s| s.to_string_lossy().into_owned()),
                    path: f.to_string_lossy().into_owned(),
                    size,
                    format,
                    error,
                }
            })
            .collect()
    })
    .await
    .map_err(join_err)
}

// ---------------------------------------------------------------- targets

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MissingTool {
    key: String,
    name: String,
    can_install: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TargetInfo {
    format: &'static Format,
    ready: bool,
    missing_tools: Vec<MissingTool>,
    route: Option<String>,
    hops: usize,
}

fn resolve_tool(name: &str) -> MissingTool {
    let n = name.to_ascii_lowercase();
    match tools::TOOLS.iter().find(|t| t.key == n || t.name.to_ascii_lowercase() == n) {
        Some(t) => MissingTool {
            key: t.key.into(),
            name: t.name.into(),
            can_install: refract_external::install::can_install(t.key),
        },
        None => MissingTool { key: name.into(), name: name.into(), can_install: false },
    }
}

fn target_info(t: refract_core::Target) -> TargetInfo {
    TargetInfo {
        format: t.format,
        ready: t.route.is_some(),
        hops: t.route.as_ref().map_or(0, |r| r.steps.len()),
        route: t.route.as_ref().map(refract_core::Route::describe),
        missing_tools: t.missing_tools.iter().map(|s| resolve_tool(s)).collect(),
    }
}

#[tauri::command]
pub async fn targets(state: State<'_, AppState>, from: String) -> CmdResult<Vec<TargetInfo>> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        engine.read().unwrap().targets(&from).into_iter().map(target_info).collect()
    })
    .await
    .map_err(join_err)
}

#[tauri::command]
pub async fn common_targets(state: State<'_, AppState>, froms: Vec<String>) -> CmdResult<Vec<TargetInfo>> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let engine = engine.read().unwrap();
        let mut uniq: Vec<String> = Vec::new();
        for f in froms {
            if !uniq.contains(&f) {
                uniq.push(f);
            }
        }
        let mut acc: Option<Vec<TargetInfo>> = None;
        for f in &uniq {
            let ts: Vec<TargetInfo> =
                engine.targets(f).into_iter().filter(refract_core::Target::ready).map(target_info).collect();
            acc = Some(match acc {
                None => ts,
                Some(prev) => prev.into_iter().filter(|p| ts.iter().any(|t| t.format.id == p.format.id)).collect(),
            });
        }
        acc.unwrap_or_default()
    })
    .await
    .map_err(join_err)
}

#[derive(Serialize)]
pub struct EngineChoice {
    id: &'static str,
    name: &'static str,
}

#[derive(Serialize)]
pub struct RouteInfo {
    options: Vec<OptionSpec>,
    /// One entry per backend able to do the final step, cheapest first.
    engines: Vec<EngineChoice>,
}

#[tauri::command]
pub async fn route_options(state: State<'_, AppState>, from: String, to: String) -> CmdResult<RouteInfo> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let engine = engine.read().unwrap();
        let empty = RouteInfo { options: vec![], engines: vec![] };
        let (Some(f), Some(t)) = (format::get(&from), format::get(&to)) else { return empty };
        // Missing tools still get a form (used for presets), so plan ignoring availability.
        let options = engine.graph().shortest(f.id, t.id, &|_| true).map_or_default(|r| engine.options_for(&r));
        let mut engines: Vec<EngineChoice> = Vec::new();
        for r in engine.alternatives(f.id, t.id) {
            if let Some(last) = r.steps.last()
                && !engines.iter().any(|e| e.id == last.backend)
            {
                let name = engine.backend(last.backend).map_or(last.backend, |b| b.name());
                engines.push(EngineChoice { id: last.backend, name });
            }
        }
        RouteInfo { options, engines }
    })
    .await
    .map_err(join_err)
}

// ---------------------------------------------------------------- convert

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    id: String,
    input: String,
    #[serde(default)]
    from: Option<String>,
    to: String,
    #[serde(default)]
    options: BTreeMap<String, String>,
    #[serde(default)]
    output_dir: Option<String>,
    /// Same-format compression instead of a conversion.
    #[serde(default)]
    compress: Option<CompressSpec>,
    /// Output file name pattern (`{date}_{name}`); empty keeps the default naming.
    #[serde(default)]
    name: Option<String>,
    /// 1-based position in the batch, for `{n}`.
    #[serde(default)]
    n: usize,
}

/// Output path from the job's name pattern, or `None` to keep the default naming.
fn pattern_output(job: &Job, input: &Path, ext: &str, dir: Option<&Path>) -> Option<PathBuf> {
    use refract_core::naming::{self, NameParts};
    let pattern = job.name.as_deref().map(str::trim).filter(|p| !p.is_empty())?;
    let (width, height) = if naming::uses_dimensions(pattern) {
        refract_external::video_tools::media_dimensions(input).map_or((None, None), |(w, h)| (Some(w), Some(h)))
    } else {
        (None, None)
    };
    let parts = NameParts { input, n: job.n.max(1), format: ext, width, height };
    Some(naming::named_output(input, ext, dir, pattern, &parts))
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CompressSpec {
    level: u8,
    /// Explicit advanced option values.
    #[serde(default)]
    opts: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default)]
    overwrite: bool,
    #[serde(default)]
    concurrency: Option<usize>,
}

#[derive(Serialize, Clone)]
struct Progress {
    id: String,
    progress: f32,
}
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Done {
    id: String,
    outputs: Vec<String>,
    elapsed_ms: u64,
    output_bytes: Option<u64>,
    note: Option<String>,
}
#[derive(Serialize, Clone)]
struct Failed {
    id: String,
    message: String,
    code: String,
}

fn default_concurrency() -> usize {
    std::thread::available_parallelism().map_or(2, std::num::NonZero::get).clamp(1, 6)
}

fn run_job(engine: &SharedEngine, pool: &Pool, handle: &AppHandle, job: Job, overwrite: bool) {
    let cancel = pool.get(&job.id);
    let fail = |e: Error| {
        let _ = handle.emit("job-error", Failed { id: job.id.clone(), message: e.to_string(), code: e.code().into() });
    };
    if cancel.is_cancelled() {
        fail(Error::Cancelled);
        pool.forget(&job.id);
        return;
    }
    if let Some(spec) = job.compress.clone() {
        run_compress(pool, handle, job, spec, overwrite);
        return;
    }
    let Some(to) = format::get(&job.to) else {
        fail(Error::UnknownFormat(job.to.clone()));
        pool.forget(&job.id);
        return;
    };
    let input = PathBuf::from(&job.input);
    let out_dir = job.output_dir.as_deref().filter(|s| !s.is_empty()).map(PathBuf::from);
    let wanted = pattern_output(&job, &input, to.primary_ext(), out_dir.as_deref())
        .unwrap_or_else(|| default_output(&input, to, out_dir.as_deref()));
    let output = pool.reserve(&wanted, overwrite);
    crate::watch::note_output(&output);
    let from: Option<&'static str> = job.from.as_deref().and_then(format::get).map(|f| f.id);
    let req = ConvertRequest {
        input,
        output: output.clone(),
        from,
        to: to.id,
        options: Options(job.options.clone()),
        overwrite,
    };
    let last = AtomicU32::new(0);
    let last_t = Mutex::new(Instant::now());
    let progress = |f: f32| {
        let pct = (f.clamp(0.0, 1.0) * 100.0) as u32;
        if pct == last.load(Ordering::Relaxed) {
            return;
        }
        let mut t = last_t.lock().unwrap();
        if pct < 100 && t.elapsed().as_millis() < 80 {
            return;
        }
        *t = Instant::now();
        last.store(pct, Ordering::Relaxed);
        let _ = handle.emit("job-progress", Progress { id: job.id.clone(), progress: f });
    };
    let _ = handle.emit("job-progress", Progress { id: job.id.clone(), progress: 0.0 });
    // a copy of the pointer, not the lock: this can take hours
    let engine = engine.read().unwrap().clone();
    let result = engine.convert(&req, &progress, &cancel);
    pool.release(&output);
    pool.forget(&job.id);
    match result {
        Ok(rep) => {
            let _ = handle.emit(
                "job-done",
                Done {
                    id: job.id.clone(),
                    outputs: rep.outputs.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
                    elapsed_ms: rep.elapsed_ms as u64,
                    output_bytes: rep.outputs.first().and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len()),
                    note: None,
                },
            );
        }
        Err(e) => fail(e),
    }
}

fn run_compress(pool: &Pool, handle: &AppHandle, job: Job, spec: CompressSpec, overwrite: bool) {
    let cancel = pool.get(&job.id);
    let input = PathBuf::from(&job.input);
    let id = job.from.clone().unwrap_or_default();
    let out_dir = job.output_dir.as_deref().filter(|s| !s.is_empty()).map(PathBuf::from);
    let params = refract_compress::Params { level: spec.level.min(100), opts: spec.opts };
    let ext = refract_compress::plan(&id, &params).output_format;
    let wanted = pattern_output(&job, &input, &ext, out_dir.as_deref())
        .unwrap_or_else(|| refract_compress::default_output(&input, out_dir.as_deref(), Some(&ext)));
    let output = pool.reserve(&wanted, overwrite);
    crate::watch::note_output(&output);
    let scratch = std::env::temp_dir().join(format!("refract-job-{}-{}", std::process::id(), job.id));
    let _ = std::fs::create_dir_all(&scratch);
    let started = Instant::now();
    let progress = |f: f32| {
        let _ = handle.emit("job-progress", Progress { id: job.id.clone(), progress: f });
    };
    let ctx = refract_core::Ctx::new(&progress, &cancel, &scratch);
    let result = refract_compress::compress_noted(&input, &output, &id, &params, &ctx);
    let _ = std::fs::remove_dir_all(&scratch);
    pool.release(&output);
    pool.forget(&job.id);
    match result {
        Ok(note) => {
            let _ = handle.emit(
                "job-done",
                Done {
                    id: job.id.clone(),
                    outputs: vec![output.to_string_lossy().into_owned()],
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    output_bytes: std::fs::metadata(&output).ok().map(|m| m.len()),
                    note,
                },
            );
        }
        Err(e) => {
            let _ =
                handle.emit("job-error", Failed { id: job.id.clone(), message: e.to_string(), code: e.code().into() });
        }
    }
}

/// What the controls show for a format at a level (instant; no encoding).
#[tauri::command]
pub fn compress_plan(format: String, level: u8, opts: Option<BTreeMap<String, String>>) -> refract_compress::Plan {
    refract_compress::plan(&format, &refract_compress::Params { level: level.min(100), opts: opts.unwrap_or_default() })
}

/// Estimated size after compressing (encodes a sample / the real file; call debounced).
#[tauri::command]
pub async fn compress_estimate(
    path: String,
    format: String,
    level: u8,
    opts: Option<BTreeMap<String, String>>,
) -> CmdResult<refract_compress::Estimate> {
    // Only the latest estimate matters: cancel the one still running (slider drags start many).
    static RUNNING: Mutex<Option<refract_core::CancelToken>> = Mutex::new(None);
    let token = refract_core::CancelToken::new();
    if let Some(prev) = RUNNING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).replace(token.clone()) {
        prev.cancel();
    }
    tauri::async_runtime::spawn_blocking(move || {
        let p = refract_compress::Params { level: level.min(100), opts: opts.unwrap_or_default() };
        refract_compress::estimate(Path::new(&path), &format, &p, &token).map_err(|e| e.to_string())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub fn convert(handle: AppHandle, state: State<'_, AppState>, jobs: Vec<Job>, settings: Settings) {
    let limit = settings.concurrency.unwrap_or_else(default_concurrency).clamp(1, 16);
    let overwrite = settings.overwrite;
    for job in jobs {
        // Register the token now so cancel works while the job is still queued.
        state.pool.token(&job.id);
        let h = handle.clone();
        let engine = state.engine.clone();
        let pool = state.pool.clone();
        state.pool.submit(
            limit,
            Box::new(move || {
                run_job(&engine, &pool, &h, job, overwrite);
            }),
        );
    }
}

#[tauri::command]
pub fn cancel_job(state: State<'_, AppState>, id: String) {
    state.pool.cancel(&id);
}

#[tauri::command]
pub fn cancel_all(state: State<'_, AppState>) {
    state.pool.cancel_all();
}

// ---------------------------------------------------------------- tools

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    key: &'static str,
    name: &'static str,
    unlocks: &'static str,
    homepage: &'static str,
    path: Option<String>,
    can_install: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    backends: Vec<refract_core::BackendStatus>,
    tools: Vec<ToolStatus>,
    /// winget or Homebrew is there, so engines can be installed with one click.
    package_manager: bool,
    cpus: usize,
    /// Whisper models present on disk (`tiny`, `base`, ...).
    whisper_models: Vec<&'static str>,
    version: &'static str,
}

#[tauri::command]
pub async fn backend_status(state: State<'_, AppState>) -> CmdResult<Status> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let backends = engine.read().unwrap().status();
        let tools = tools::TOOLS
            .iter()
            .map(|t| {
                let path = tools::find(t.key);
                ToolStatus {
                    key: t.key,
                    name: t.name,
                    unlocks: t.unlocks,
                    homepage: t.homepage,
                    path: path.map(|p| p.to_string_lossy().into_owned()),
                    can_install: refract_external::install::can_install(t.key),
                }
            })
            .collect();
        Status {
            backends,
            tools,
            package_manager: refract_external::install::has_package_manager(),
            cpus: default_concurrency(),
            whisper_models: refract_external::whisper::installed_models(),
            version: env!("CARGO_PKG_VERSION"),
        }
    })
    .await
    .map_err(join_err)
}

/// `f` for every tool key at the same time, one thread each: the work is waiting for processes and folders.
fn for_each_tool<T: Send>(f: impl Fn(&'static str) -> Option<T> + Sync) -> Vec<T> {
    let f = &f;
    std::thread::scope(|s| {
        let threads: Vec<_> = tools::TOOLS.iter().map(|t| s.spawn(move || f(t.key))).collect();
        threads.into_iter().filter_map(|t| t.join().ok().flatten()).collect()
    })
}

/// Versions of the installed tools. Starts every one of them, which takes seconds, so it is not part of
/// [`backend_status`].
#[tauri::command]
pub async fn tool_versions() -> CmdResult<BTreeMap<&'static str, String>> {
    tauri::async_runtime::spawn_blocking(|| {
        for_each_tool(|key| Some((key, tools::version(key)?))).into_iter().collect()
    })
    .await
    .map_err(join_err)
}

/// Let video conversions use the graphics card.
#[tauri::command]
pub fn set_gpu(on: bool) {
    refract_external::gpu::set_enabled(on);
}

/// The hardware video encoder of this computer, if there is one that works.
#[tauri::command]
pub async fn gpu_name() -> CmdResult<Option<&'static str>> {
    tauri::async_runtime::spawn_blocking(|| refract_external::gpu::detect().map(refract_external::gpu::Gpu::name))
        .await
        .map_err(join_err)
}

#[derive(Serialize, Clone)]
struct Installed {
    key: String,
    ok: bool,
    message: String,
}

#[derive(Serialize, Clone)]
struct InstallProgress {
    key: String,
    progress: f32,
}

#[tauri::command]
pub fn install_tool(handle: AppHandle, state: State<'_, AppState>, key: String) {
    let engine = state.engine.clone();
    std::thread::spawn(move || {
        let report = |f: f32| {
            let _ = handle.emit("tool-install-progress", InstallProgress { key: key.clone(), progress: f });
        };
        let res = match key.strip_prefix("whisper-model:") {
            // A speech model for an already installed Whisper (installs Whisper first if it is missing).
            Some(model) => {
                let model = model.to_string();
                if tools::find("whisper").is_none() {
                    refract_external::install::install_whisper(&mut |f| report(f * 0.5)).and_then(|_| {
                        refract_external::install::install_whisper_model(&model, &mut |f| report(0.5 + f * 0.5))
                    })
                } else {
                    refract_external::install::install_whisper_model(&model, &mut |f| report(f))
                }
            }
            None if key == "bg-model" => refract_external::install::install_bg_model(&mut |f| report(f)),
            None if key == "whisper" => refract_external::install::install_whisper(&mut |f| report(f)),
            None => refract_external::install::install_tool(&key),
        }
        .map_err(|e| e.to_string());
        if res.is_ok() {
            crate::rebuild_engine(&engine);
        }
        let (ok, message) = match res {
            Ok(m) => (true, m),
            Err(m) => (false, m),
        };
        let _ = handle.emit("tool-installed", Installed { key, ok, message });
    });
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDisk {
    key: String,
    size: Option<u64>,
    removal: refract_external::install::Removal,
}

/// Disk size and how to remove each installed tool (walks folders, so it runs off the UI thread).
#[tauri::command]
pub async fn tool_disk() -> CmdResult<Vec<ToolDisk>> {
    tauri::async_runtime::spawn_blocking(|| {
        for_each_tool(|key| {
            (key != "ffprobe" && tools::find(key).is_some()).then(|| ToolDisk {
                key: key.to_string(),
                size: refract_external::install::tool_size(key),
                removal: refract_external::install::removal(key),
            })
        })
    })
    .await
    .map_err(|e| e.to_string())
}

/// Remove an installed tool, then re-check what every backend can do.
#[tauri::command]
pub async fn uninstall_tool(state: State<'_, AppState>, key: String) -> CmdResult<String> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let res = refract_external::install::uninstall_tool(&key).map_err(|e| e.to_string());
        crate::rebuild_engine(&engine);
        res
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------- misc

#[tauri::command]
pub fn open_path(handle: AppHandle, path: String) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    handle.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reveal_path(handle: AppHandle, path: String) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    handle.opener().reveal_item_in_dir(path).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- metadata

/// Fields and values of a file's metadata (dates, EXIF, tags, ...).
#[tauri::command]
pub async fn meta_read(path: String) -> CmdResult<refract_meta::Meta> {
    tauri::async_runtime::spawn_blocking(move || refract_meta::read(Path::new(&path)).map_err(|e| e.to_string()))
        .await
        .map_err(join_err)?
}

/// Edit metadata in place (only the file the user opened in the Metadata view).
#[tauri::command]
pub async fn meta_write(path: String, changes: refract_meta::Changes) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        refract_meta::write(Path::new(&path), &changes).map_err(|e| e.to_string())
    })
    .await
    .map_err(join_err)?
}

#[derive(Serialize)]
pub struct StripResult {
    path: String,
    removed: Vec<String>,
    error: Option<String>,
}

/// Remove metadata from each file in place; one failing file doesn't stop the others.
#[tauri::command]
pub async fn meta_strip(
    paths: Vec<String>,
    options: Option<refract_meta::StripOptions>,
) -> CmdResult<Vec<StripResult>> {
    tauri::async_runtime::spawn_blocking(move || {
        let opts = options.unwrap_or_default();
        paths
            .into_iter()
            .map(|path| match refract_meta::strip(Path::new(&path), &opts) {
                Ok(r) => StripResult { path, removed: r.removed, error: None },
                Err(e) => StripResult { path, removed: vec![], error: Some(e.to_string()) },
            })
            .collect()
    })
    .await
    .map_err(join_err)
}

#[tauri::command]
pub fn paths_exist(paths: Vec<String>) -> Vec<bool> {
    paths.iter().map(|p| Path::new(p).exists()).collect()
}

/// Put files on the clipboard so they can be pasted into Explorer, Finder, Discord, mail...
#[tauri::command]
pub fn copy_files(paths: Vec<String>) -> CmdResult<()> {
    if paths.is_empty() {
        return Err("Nothing to copy".into());
    }
    if let Some(p) = paths.iter().find(|p| !Path::new(p).exists()) {
        return Err(format!("File no longer exists: {p}"));
    }
    crate::clipboard::write_files(&paths)
}

#[tauri::command]
pub async fn thumbnail(path: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = Path::new(&path);
        if std::fs::metadata(p).ok()?.len() > 40 * 1024 * 1024 {
            return None;
        }
        let img = image::open(p).ok()?.thumbnail(64, 64);
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).ok()?;
        Some(base64::engine::general_purpose::STANDARD.encode(buf.into_inner()))
    })
    .await
    .ok()
    .flatten()
}

/// Files the app was started with: from the command line (e.g. "Open with") or, on macOS, handed over by Finder.
#[tauri::command]
pub fn initial_files() -> Vec<String> {
    let mut files: Vec<String> =
        std::env::args().skip(1).filter(|a| !a.starts_with('-') && Path::new(a).exists()).collect();
    files.extend(crate::opened::take());
    files
}
