//! 7-Zip: read RAR / CAB / ISO / 7z and repack as ZIP / 7z / TAR.

use refract_core::{
    Availability, Backend, COST_EXTERNAL, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest, tools,
};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub struct SevenZip;

static SOURCES: &[&str] = &["rar", "cab", "iso", "7z", "cbr"];
static TARGETS: &[&str] = &["zip", "7z", "tar"];

/// 7-Zip archive type switch for a target id.
fn archive_type(to: &str) -> Option<&'static str> {
    Some(match to {
        "zip" | "cbz" => "-tzip",
        "7z" | "cb7" => "-t7z",
        "tar" => "-ttar",
        _ => return None,
    })
}

pub(crate) fn extract_args(input: &Path, dest: &Path) -> Vec<OsString> {
    let mut o = OsString::from("-o");
    o.push(dest.as_os_str());
    vec!["x".into(), "-y".into(), "-aoa".into(), o, "--".into(), input.as_os_str().to_owned()]
}

/// Arguments for repacking; must run with the extracted directory as the working directory.
pub(crate) fn pack_args(output: &Path, to: &str, level: i64) -> Result<Vec<OsString>> {
    let ty = archive_type(to).ok_or_else(|| Error::Unsupported(format!("7-Zip cannot write {to}")))?;
    let mut a: Vec<OsString> = vec!["a".into(), ty.into(), "-y".into()];
    if to != "tar" {
        a.push(format!("-mx={}", level.clamp(0, 9)).into());
    }
    a.push("--".into());
    a.push(output.as_os_str().to_owned());
    a.push("*".into());
    Ok(a)
}

impl Backend for SevenZip {
    fn id(&self) -> &'static str {
        "7zip"
    }
    fn name(&self) -> &'static str {
        "7-Zip"
    }
    fn availability(&self) -> Availability {
        crate::availability("7z")
    }

    fn edges(&self) -> Vec<Edge> {
        let mut v = crate::matrix(SOURCES, TARGETS, COST_EXTERNAL);
        for f in ["cbr", "cb7", "cbt"] {
            v.push(Edge::new(f, "cbz", COST_EXTERNAL));
        }
        v.push(Edge::new("cbz", "cb7", COST_EXTERNAL));
        v
    }

    fn options(&self, _from: &Format, to: &Format) -> Vec<OptionSpec> {
        if to.id == "tar" {
            Vec::new()
        } else {
            vec![OptionSpec::int("compression-level", "Compression level", 0, 9, 5)]
        }
    }

    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        let exe = crate::tool_path("7z")?;
        let dir = ctx.scratch.join("extracted");
        std::fs::create_dir_all(&dir)?;
        ctx.check_cancel()?;

        let mut cmd = tools::command(&exe);
        cmd.args(extract_args(req.input, &dir));
        tools::run("7-Zip", cmd, ctx.cancel_token())?;
        ctx.progress(0.5);
        if std::fs::read_dir(&dir)?.next().is_none() {
            return Err(Error::tool("7-Zip", "the archive contained no files"));
        }

        if req.output.exists() {
            let _ = std::fs::remove_file(req.output);
        }
        // 7z resolves `*` itself (no shell involved) relative to the working directory.
        let out_abs = std::path::absolute(req.output).unwrap_or_else(|_| req.output.to_path_buf());
        let mut cmd = tools::command(&exe);
        cmd.current_dir(&dir).args(pack_args(&out_abs, req.to.id, req.options.i64_or("compression-level", 5))?);
        tools::run("7-Zip", cmd, ctx.cancel_token())?;
        if !req.output.is_file() {
            return Err(Error::tool("7-Zip", "finished but produced no output file"));
        }
        Ok(vec![req.output.to_path_buf()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: Vec<OsString>) -> Vec<String> {
        v.into_iter().map(|x| x.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn edges_known() {
        crate::testutil::assert_edges_known(&SevenZip);
    }

    #[test]
    fn args() {
        let a = s(extract_args(Path::new("in.rar"), Path::new("d")));
        assert_eq!(a, ["x", "-y", "-aoa", "-od", "--", "in.rar"]);
        let a = s(pack_args(Path::new("o.zip"), "zip", 7).unwrap());
        assert_eq!(a, ["a", "-tzip", "-y", "-mx=7", "--", "o.zip", "*"]);
        let a = s(pack_args(Path::new("o.tar"), "tar", 7).unwrap());
        assert_eq!(a, ["a", "-ttar", "-y", "--", "o.tar", "*"]);
        assert!(pack_args(Path::new("o"), "rar", 1).is_err());
    }
}
