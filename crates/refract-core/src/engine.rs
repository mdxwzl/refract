//! The [`Engine`]: holds all backends, plans routes and executes conversions.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::backend::{Availability, BackendRef, CancelToken, Ctx, StepRequest};
use crate::graph::{Graph, Route};
use crate::{Error, Format, OptionSpec, Options, Result, format};

#[derive(Debug, Clone, Serialize)]
pub struct BackendStatus {
    pub id: &'static str,
    pub name: &'static str,
    pub availability: Availability,
    pub edges: usize,
}

/// A format reachable from some source format.
#[derive(Debug, Clone, Serialize)]
pub struct Target {
    pub format: &'static Format,
    /// Route using only available backends, if any.
    pub route: Option<Route>,
    /// If no available route exists: tools that would unlock it.
    pub missing_tools: Vec<String>,
}

impl Target {
    pub fn ready(&self) -> bool {
        self.route.is_some()
    }
}

#[derive(Debug, Clone)]
pub struct ConvertRequest {
    pub input: PathBuf,
    /// Desired output file. For multi-output routes, sibling numbered files may be written.
    pub output: PathBuf,
    /// Source format; detected from content when `None`.
    pub from: Option<&'static str>,
    pub to: &'static str,
    pub options: Options,
    pub overwrite: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConvertReport {
    pub input: PathBuf,
    pub outputs: Vec<PathBuf>,
    pub from: &'static str,
    pub to: &'static str,
    pub route: Route,
    pub elapsed_ms: u128,
}

/// Reserved option key: force the backend of the final step (`-o via=tesseract`).
pub const VIA_OPTION: &str = "via";

pub struct Engine {
    backends: Vec<BackendRef>,
    avail: Vec<Availability>,
    graph: Graph,
}

impl Engine {
    /// Build the engine. Checks every backend's availability once.
    pub fn new(backends: Vec<BackendRef>) -> Self {
        let avail = backends.iter().map(|b| b.availability()).collect();
        let edges: Vec<_> = backends.iter().map(|b| (b.id(), b.edges())).collect();
        let graph = Graph::new(&edges);
        Self { backends, avail, graph }
    }

    /// Re-check availability (after the user installed a tool).
    pub fn refresh(&mut self) {
        crate::tools::clear_cache();
        self.avail = self.backends.iter().map(|b| b.availability()).collect();
    }

    pub fn backends(&self) -> &[BackendRef] {
        &self.backends
    }

    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    pub fn backend(&self, id: &str) -> Option<&BackendRef> {
        self.backends.iter().find(|b| b.id() == id)
    }

    pub fn status(&self) -> Vec<BackendStatus> {
        self.backends
            .iter()
            .zip(&self.avail)
            .map(|(b, a)| BackendStatus { id: b.id(), name: b.name(), availability: a.clone(), edges: b.edges().len() })
            .collect()
    }

    fn ready(&self, i: usize) -> bool {
        self.avail[i].is_ready()
    }

    /// Best route using available backends. If the only routes need missing
    /// tools, returns [`Error::ToolMissing`]; if none exist, [`Error::NoRoute`].
    pub fn route(&self, from: &str, to: &str) -> Result<Route> {
        let from_f = format::require(from)?;
        let to_f = format::require(to)?;
        if let Some(r) = self.graph.shortest(from_f.id, to_f.id, &|i| self.ready(i)) {
            return Ok(r);
        }
        if let Some(r) = self.graph.shortest(from_f.id, to_f.id, &|_| true) {
            let missing = self.missing_tools(&r);
            let tool = missing.first().cloned().unwrap_or_default();
            let hint = self
                .route_missing_availability(&r)
                .and_then(|a| match a {
                    Availability::Missing { hint, .. } => Some(hint),
                    _ => None,
                })
                .unwrap_or_default();
            return Err(Error::ToolMissing { from: from_f.id.into(), to: to_f.id.into(), tool, hint });
        }
        Err(Error::NoRoute { from: from_f.id.into(), to: to_f.id.into() })
    }

    /// Like [`route`](Self::route) but, when `via` is given, the final step
    /// must be performed by that backend (e.g. `tesseract` for a searchable
    /// PDF, or `ffmpeg` for animated output). Pass the reserved option
    /// [`VIA_OPTION`] to [`convert`](Self::convert) for the same effect.
    pub fn route_via(&self, from: &str, to: &str, via: Option<&str>) -> Result<Route> {
        let Some(via) = via.filter(|v| !v.is_empty() && *v != "auto") else { return self.route(from, to) };
        let from_f = format::require(from)?;
        let to_f = format::require(to)?;
        let bi = self.graph.backend_index(via).ok_or_else(|| Error::InvalidOption {
            key: VIA_OPTION.into(),
            message: format!("unknown backend '{via}'"),
        })?;
        if !self.ready(bi) {
            let (tool, hint) = match &self.avail[bi] {
                Availability::Missing { tool, hint } => (tool.clone(), hint.clone()),
                Availability::Ready => (via.to_string(), String::new()),
            };
            return Err(Error::ToolMissing { from: from_f.id.into(), to: to_f.id.into(), tool, hint });
        }
        self.graph
            .shortest_via_last(from_f.id, to_f.id, bi, &|i| self.ready(i))
            .ok_or_else(|| Error::NoRoute { from: from_f.id.into(), to: format!("{} via {via}", to_f.id) })
    }

    /// Backends that can perform the final step into `to` from `from`
    /// (directly or after available intermediate steps), cheapest first.
    pub fn alternatives(&self, from: &str, to: &str) -> Vec<Route> {
        let (Some(f), Some(t)) = (format::get(from), format::get(to)) else { return vec![] };
        let mut v: Vec<Route> = (0..self.backends.len())
            .filter(|&i| self.ready(i))
            .filter_map(|i| self.graph.shortest_via_last(f.id, t.id, i, &|j| self.ready(j)))
            .collect();
        v.sort_by_key(|r| r.cost);
        v
    }

    fn route_missing_availability(&self, r: &Route) -> Option<Availability> {
        r.backends().find_map(|b| {
            let i = self.graph.backend_index(b)?;
            (!self.ready(i)).then(|| self.avail[i].clone())
        })
    }

    fn missing_tools(&self, r: &Route) -> Vec<String> {
        let mut v = Vec::new();
        for b in r.backends() {
            if let Some(i) = self.graph.backend_index(b)
                && let Availability::Missing { tool, .. } = &self.avail[i]
                && !v.contains(tool)
            {
                v.push(tool.clone());
            }
        }
        v
    }

    /// Every format `from` can be converted to, sorted by category then name.
    /// Includes targets that need a missing tool (with `route: None`).
    pub fn targets(&self, from: &str) -> Vec<Target> {
        let Some(from_f) = format::get(from) else { return Vec::new() };
        let ready = self.graph.shortest_all(from_f.id, &|i| self.ready(i));
        let all = self.graph.shortest_all(from_f.id, &|_| true);
        let mut out: Vec<Target> = all
            .into_iter()
            .filter_map(|(id, any_route)| {
                let f = format::get(id)?;
                Some(match ready.get(id) {
                    Some(r) => Target { format: f, route: Some(r.clone()), missing_tools: vec![] },
                    None => Target { format: f, route: None, missing_tools: self.missing_tools(&any_route) },
                })
            })
            .collect();
        out.sort_by(|a, b| a.format.category.cmp(&b.format.category).then(a.format.name.cmp(b.format.name)));
        out
    }

    /// Formats something can be converted to, whether or not the tool is installed.
    pub fn output_formats(&self) -> std::collections::HashSet<&'static str> {
        self.graph.outputs()
    }

    /// Options the user can set for a route (those of its final step).
    pub fn options_for(&self, route: &Route) -> Vec<OptionSpec> {
        let Some(last) = route.steps.last() else { return vec![] };
        let (Some(b), Some(from), Some(to)) =
            (self.backend(last.backend), format::get(last.from), format::get(last.to))
        else {
            return vec![];
        };
        b.options(from, to)
    }

    /// Validate user options against the route's specs. Unknown keys are
    /// allowed (presets may carry options for other formats) but logged.
    pub fn validate_options(&self, route: &Route, opts: &Options) -> Result<()> {
        let specs = self.options_for(route);
        for (k, v) in &opts.0 {
            if k == VIA_OPTION {
                continue;
            }
            match specs.iter().find(|s| s.key == k) {
                Some(s) => s.validate(v)?,
                None => tracing::debug!("option '{k}' is not used by {}", route.describe()),
            }
        }
        Ok(())
    }

    /// Detect, plan and run a conversion.
    pub fn convert(
        &self,
        req: &ConvertRequest,
        progress: &(dyn Fn(f32) + Send + Sync),
        cancel: &CancelToken,
    ) -> Result<ConvertReport> {
        let started = Instant::now();
        let from = match req.from {
            Some(f) => format::require(f)?,
            None => crate::detect::detect(&req.input)?,
        };
        let to = format::require(req.to)?;
        let route = self.route_via(from.id, to.id, req.options.str(VIA_OPTION))?;
        self.validate_options(&route, &req.options)?;

        let out_dir = req
            .output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
        std::fs::create_dir_all(&out_dir)?;
        if !req.overwrite && req.output.exists() {
            return Err(Error::OutputExists(req.output.clone()));
        }

        // Scratch dir next to the output so the final move is a cheap rename.
        let scratch = tempfile::Builder::new()
            .prefix(".refract-")
            .tempdir_in(&out_dir)
            .or_else(|_| tempfile::Builder::new().prefix("refract-").tempdir())?;

        let n = route.steps.len();
        let mut current_input = req.input.clone();
        let mut produced: Vec<PathBuf> = Vec::new();
        let final_name = req.output.file_name().map_or_else(|| "output".into(), std::ffi::OsStr::to_os_string);

        for (i, step) in route.steps.iter().enumerate() {
            if cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let backend =
                self.backend(step.backend).ok_or_else(|| Error::Other(format!("backend {} vanished", step.backend)))?;
            let step_from = format::require(step.from)?;
            let step_to = format::require(step.to)?;
            let is_last = i + 1 == n;
            let step_out = if is_last {
                scratch.path().join(&final_name)
            } else {
                scratch.path().join(format!("step{i}.{}", step_to.primary_ext()))
            };
            let empty = Options::new();
            let opts = if is_last { &req.options } else { &empty };
            let step_progress = |f: f32| progress((i as f32 + f) / n as f32);
            let step_scratch = scratch.path().join(format!("s{i}"));
            std::fs::create_dir_all(&step_scratch)?;
            let ctx = Ctx::new(&step_progress, cancel, &step_scratch);
            let sreq =
                StepRequest { input: &current_input, output: &step_out, from: step_from, to: step_to, options: opts };
            tracing::info!("step {}/{}: {} → {} via {}", i + 1, n, step.from, step.to, step.backend);
            let outs = backend.convert(&sreq, &ctx)?;
            if outs.is_empty() {
                return Err(Error::tool(step.backend, "produced no output"));
            }
            if is_last {
                produced = outs;
            } else {
                current_input = outs.into_iter().next().unwrap();
            }
        }

        // Move results into place.
        let mut finals = Vec::with_capacity(produced.len());
        for p in &produced {
            let name = p.file_name().ok_or_else(|| Error::Other("output has no file name".into()))?;
            let dest = out_dir.join(name);
            if dest.exists() {
                if !req.overwrite {
                    return Err(Error::OutputExists(dest));
                }
                if dest.is_dir() {
                    std::fs::remove_dir_all(&dest)?;
                } else {
                    std::fs::remove_file(&dest)?;
                }
            }
            move_path(p, &dest)?;
            finals.push(dest);
        }
        progress(1.0);
        Ok(ConvertReport {
            input: req.input.clone(),
            outputs: finals,
            from: from.id,
            to: to.id,
            route,
            elapsed_ms: started.elapsed().as_millis(),
        })
    }
}

fn move_path(from: &Path, to: &Path) -> Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    if from.is_dir() {
        copy_dir(from, to)?;
    } else {
        std::fs::copy(from, to)?;
    }
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let dest = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &dest)?;
        } else {
            std::fs::copy(e.path(), dest)?;
        }
    }
    Ok(())
}

/// Default output path: `<out_dir or input dir>/<input stem>.<target ext>`.
/// Handles double extensions (`a.tar.gz` → stem `a`).
pub fn default_output(input: &Path, to: &Format, out_dir: Option<&Path>) -> PathBuf {
    let dir = out_dir.map_or_else(|| input.parent().map_or_default(Path::to_path_buf), Path::to_path_buf);
    dir.join(format!("{}.{}", source_stem(input), to.primary_ext()))
}

/// The file name without its extension; knows double extensions (`a.tar.gz` → `a`).
pub fn source_stem(input: &Path) -> String {
    let name = input.file_name().and_then(|s| s.to_str()).unwrap_or("output");
    match format::from_path(input) {
        Some(f) => f
            .extensions
            .iter()
            .filter_map(|e| {
                let suffix = format!(".{e}");
                (name.len() > suffix.len() && name.to_ascii_lowercase().ends_with(&suffix))
                    .then(|| &name[..name.len() - suffix.len()])
            })
            .max_by_key(|s| std::cmp::Reverse(s.len()))
            .unwrap_or_else(|| name.split('.').next().unwrap_or(name)),
        None => input.file_stem().and_then(|s| s.to_str()).unwrap_or("output"),
    }
    .to_string()
}

/// If `path` exists, return `name (1).ext`, `name (2).ext`, … that doesn't.
pub fn unique_path(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("output");
    let (stem, ext) = match format::from_path(path) {
        Some(f) => {
            let e = f.extensions.iter().find(|e| name.to_ascii_lowercase().ends_with(&format!(".{e}"))).copied();
            match e {
                Some(e) => (&name[..name.len() - e.len() - 1], Some(&name[name.len() - e.len()..])),
                None => (name, None),
            }
        }
        None => match name.rsplit_once('.') {
            Some((s, e)) => (s, Some(e)),
            None => (name, None),
        },
    };
    for i in 1.. {
        let candidate = match ext {
            Some(e) => format!("{stem} ({i}).{e}"),
            None => format!("{stem} ({i})"),
        };
        let p = path.with_file_name(candidate);
        if !p.exists() {
            return p;
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_output_names() {
        let png = format::get("png").unwrap();
        assert_eq!(default_output(Path::new("d/a.tar.gz"), png, None), Path::new("d").join("a.png"));
        assert_eq!(default_output(Path::new("d/My.Photo.JPG"), png, None), Path::new("d").join("My.Photo.png"));
        assert_eq!(default_output(Path::new("x.jpg"), png, Some(Path::new("out"))), Path::new("out").join("x.png"));
    }
}
