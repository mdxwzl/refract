//! refract core.
//!
//! * [`format`]  – the static registry of every known file format.
//! * [`detect`]  – figure out what a file really is (magic bytes, zip contents, text sniffing).
//! * [`backend`] – the [`Backend`] trait every converter implements, plus options/edges.
//! * [`graph`]   – the conversion graph and route planner (multi-hop Dijkstra).
//! * [`engine`]  – runs a planned route: temp files, progress, cancellation.
//! * [`tools`]   – discovery of external programs (ffmpeg, soffice, pandoc, …).

pub mod backend;
pub mod detect;
pub mod engine;
pub mod error;
pub mod format;
mod formats_table;
pub mod graph;
pub mod naming;
pub mod options;
pub mod tools;

pub use backend::{
    Availability, Backend, BackendRef, COST_EXTERNAL, COST_HEAVY, COST_LOSSY_PENALTY, COST_NATIVE, CancelToken, Ctx,
    Edge, ProgressFn, StepRequest, edges_matrix, numbered_output,
};
pub use engine::{
    BackendStatus, ConvertReport, ConvertRequest, Engine, Target, VIA_OPTION, default_output, source_stem, unique_path,
};
pub use error::{Error, Result};
pub use format::{Category, Format};
pub use graph::{Route, RouteStep};
pub use options::{OptionKind, OptionSpec, Options};
