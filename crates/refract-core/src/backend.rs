//! The [`Backend`] trait: one implementation per conversion engine.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::{Format, OptionSpec, Options, Result};

/// Whether a backend can run right now.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum Availability {
    Ready,
    /// An external tool is missing. `hint` tells the user how to get it.
    Missing {
        tool: String,
        hint: String,
    },
}

impl Availability {
    pub fn is_ready(&self) -> bool {
        matches!(self, Availability::Ready)
    }
}

/// Relative cost of an edge. The planner minimises the sum along a route.
/// Rules of thumb:
/// * `COST_NATIVE` – in-process Rust, lossless or near-lossless.
/// * `COST_EXTERNAL` – spawns a process (ffmpeg, pandoc …).
/// * `COST_HEAVY` – spawns something slow (LibreOffice, Calibre).
/// * add `COST_LOSSY_PENALTY` when the edge loses information beyond the
///   inherent nature of the target (e.g. text → image, vector → raster).
pub const COST_NATIVE: u32 = 10;
pub const COST_EXTERNAL: u32 = 30;
pub const COST_HEAVY: u32 = 60;
pub const COST_LOSSY_PENALTY: u32 = 25;

/// One directed conversion an engine can perform.
#[derive(Debug, Clone, Serialize)]
pub struct Edge {
    pub from: &'static str,
    pub to: &'static str,
    pub cost: u32,
    /// The edge can produce several output files (PDF → PNG pages,
    /// video → frames, archive extraction). Such edges are only ever used as
    /// the *final* step of a route.
    pub multi_output: bool,
}

impl Edge {
    pub fn new(from: &'static str, to: &'static str, cost: u32) -> Self {
        Self { from, to, cost, multi_output: false }
    }
    pub fn multi(mut self) -> Self {
        self.multi_output = true;
        self
    }
}

/// Build all edges `from × to` (skipping identity pairs) with one cost.
pub fn edges_matrix(from: &[&'static str], to: &[&'static str], cost: u32) -> Vec<Edge> {
    let mut v = Vec::with_capacity(from.len() * to.len());
    for f in from {
        for t in to {
            if f != t {
                v.push(Edge::new(f, t, cost));
            }
        }
    }
    v
}

/// Cancellation flag shared between the caller and running conversions.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst)
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

pub type ProgressFn = dyn Fn(f32) + Send + Sync;

/// Per-step context handed to [`Backend::convert`].
pub struct Ctx<'a> {
    progress: &'a (dyn Fn(f32) + Send + Sync + 'a),
    cancel: &'a CancelToken,
    /// Scratch directory unique to this job; removed afterwards.
    pub scratch: &'a Path,
}

impl<'a> Ctx<'a> {
    pub fn new(progress: &'a (dyn Fn(f32) + Send + Sync + 'a), cancel: &'a CancelToken, scratch: &'a Path) -> Self {
        Self { progress, cancel, scratch }
    }
    /// Report step progress in `0.0..=1.0`.
    pub fn progress(&self, fraction: f32) {
        (self.progress)(fraction.clamp(0.0, 1.0))
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
    /// Return `Err(Cancelled)` if the user cancelled. Call between units of work.
    pub fn check_cancel(&self) -> Result<()> {
        if self.is_cancelled() { Err(crate::Error::Cancelled) } else { Ok(()) }
    }
    pub fn cancel_token(&self) -> &CancelToken {
        self.cancel
    }
}

/// What a single conversion step should do.
pub struct StepRequest<'a> {
    pub input: &'a Path,
    /// Desired output path. For `multi_output` edges, backends derive sibling
    /// names from it: `<stem>-1.<ext>`, `<stem>-2.<ext>`, … (1-based, no padding
    /// unless the backend wants it) – or write exactly `output` if there is
    /// only one result.
    pub output: &'a Path,
    pub from: &'static Format,
    pub to: &'static Format,
    pub options: &'a Options,
}

/// A conversion engine.
///
/// Implementations must be cheap to construct (no process spawning in `new`)
/// and thread-safe; `convert` may run concurrently for different files.
pub trait Backend: Send + Sync {
    /// Stable id, e.g. `"native-image"`, `"ffmpeg"`.
    fn id(&self) -> &'static str;
    /// Human name, e.g. `"FFmpeg"`.
    fn name(&self) -> &'static str;
    /// Ready, or which tool is missing. May be cached by the implementation.
    fn availability(&self) -> Availability;
    /// Every conversion this backend can perform (regardless of availability).
    fn edges(&self) -> Vec<Edge>;
    /// Options that apply to a given `from → to` conversion.
    fn options(&self, _from: &Format, _to: &Format) -> Vec<OptionSpec> {
        Vec::new()
    }
    /// Perform one step. Returns the files actually written (usually just
    /// `req.output`).
    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>>;
}

pub type BackendRef = Arc<dyn Backend>;

/// Helper for multi-output backends: `out/photo.png`, 3 → `out/photo-3.png`.
pub fn numbered_output(output: &Path, n: usize) -> PathBuf {
    let stem = output.file_stem().and_then(|s| s.to_str()).unwrap_or("output");
    let ext = output.extension().and_then(|s| s.to_str());
    let name = match ext {
        Some(e) => format!("{stem}-{n}.{e}"),
        None => format!("{stem}-{n}"),
    };
    output.with_file_name(name)
}
