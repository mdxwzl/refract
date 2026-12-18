//! The `refract` command line. The binary is a thin wrapper around [`run`].

mod audio;
pub mod cli;
pub mod commands;
pub mod compress;
pub mod convert;
mod download;
mod image;
pub mod install;
mod meta;
mod paste;
mod pdf;
pub mod presets;
mod sites;
pub mod ui;
mod video;
mod watch;

use clap::{CommandFactory, Parser};
use refract_core::{CancelToken, Engine};
use std::ffi::OsString;

/// A command-line usage error (exit code 2).
#[derive(Debug)]
pub struct UsageError(pub String);

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for UsageError {}

/// Parse `args` (including argv[0]) and run. Returns the process exit code.
pub fn run(args: Vec<OsString>, engine: &Engine, cancel: &CancelToken) -> i32 {
    let cli = match cli::Cli::try_parse_from(cli::normalize_args(args)) {
        Ok(c) => c,
        Err(e) => {
            let _ = e.print();
            return if e.use_stderr() { 2 } else { 0 };
        }
    };
    let result = dispatch(&cli, engine, cancel);
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("{} {e}", ui::err_label());
            if e.downcast_ref::<UsageError>().is_some() { 2 } else { 1 }
        }
    }
}

fn dispatch(cli: &cli::Cli, engine: &Engine, cancel: &CancelToken) -> anyhow::Result<i32> {
    use cli::Command::*;
    match &cli.command {
        Convert(a) => Ok(convert::run_convert(engine, a, cancel)?.exit_code()),
        Compress(a) => compress::run(engine, a, cancel),
        Pdf(a) => pdf::run(a, cancel),
        Video(a) => video::run(a, cancel),
        Audio(a) => audio::run(a, cancel),
        Image(a) => image::run(a),
        Download(a) => download::run(engine, a, cancel),
        Meta(a) => meta::run(a),
        Sites(a) => sites::run(a, cancel),
        Watch(a) => watch::run(engine, a, cancel),
        Paste(a) => paste::run(engine, a, cancel),
        Formats(a) => commands::formats(engine, a).map(|_| 0),
        Route(a) => commands::route(engine, a),
        Options(a) => commands::options(engine, a),
        Info(a) => commands::info(engine, a),
        Doctor(j) => commands::doctor(engine, j.json).map(|_| 0),
        Tools(t) => commands::tools_cmd(t),
        Preset(p) => commands::preset_cmd(p, engine),
        Completions { shell } => {
            let mut cmd = cli::Cli::command();
            clap_complete::generate(*shell, &mut cmd, "refract", &mut std::io::stdout());
            Ok(0)
        }
    }
}

/// Verbosity from `-v` flags, for the tracing subscriber.
pub fn init_logging(args: &[OsString]) {
    let mut v = 0;
    for a in args.iter().skip(1) {
        match a.to_str() {
            Some("--verbose") => v += 1,
            Some(s)
                if s.starts_with('-') && !s.starts_with("--") && s.len() > 1 && s[1..].chars().all(|c| c == 'v') =>
            {
                v += s.len() - 1;
            }
            _ => {}
        }
    }
    let level = match v {
        0 => tracing::Level::WARN,
        1 => tracing::Level::INFO,
        2 => tracing::Level::DEBUG,
        _ => tracing::Level::TRACE,
    };
    let _ = tracing_subscriber::fmt().with_max_level(level).with_writer(std::io::stderr).without_time().try_init();
}
