//! Batch logic against a fake `txt -> md` backend (independent of the real backends).

use refract_cli::cli::ConvertArgs;
use refract_cli::convert::{Status, run_convert};
use refract_core::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Fake;
impl Backend for Fake {
    fn id(&self) -> &'static str {
        "fake"
    }
    fn name(&self) -> &'static str {
        "Fake"
    }
    fn availability(&self) -> Availability {
        Availability::Ready
    }
    fn edges(&self) -> Vec<Edge> {
        vec![Edge::new("txt", "md", COST_NATIVE)]
    }
    fn convert(&self, req: &StepRequest, _ctx: &Ctx) -> Result<Vec<PathBuf>> {
        std::fs::copy(req.input, req.output)?;
        Ok(vec![req.output.to_path_buf()])
    }
}

fn engine() -> Engine {
    Engine::new(vec![Arc::new(Fake)])
}

fn args(inputs: &[&Path], to: &str) -> ConvertArgs {
    ConvertArgs {
        inputs: inputs.iter().map(|p| p.to_string_lossy().into()).collect(),
        to: Some(to.into()),
        quiet: true,
        ..Default::default()
    }
}

#[test]
fn converts_next_to_input_and_avoids_collisions() {
    let d = tempfile::tempdir().unwrap();
    let a = d.path().join("a.txt");
    std::fs::write(&a, "hi").unwrap();
    std::fs::write(d.path().join("a.md"), "existing").unwrap();
    let s = run_convert(&engine(), &args(&[&a], "md"), &CancelToken::new()).unwrap();
    assert_eq!(s.converted, 1);
    assert_eq!(s.exit_code(), 0);
    assert_eq!(std::fs::read_to_string(d.path().join("a.md")).unwrap(), "existing");
    assert_eq!(std::fs::read_to_string(d.path().join("a (1).md")).unwrap(), "hi");
}

#[test]
fn overwrite_and_skip_existing() {
    let d = tempfile::tempdir().unwrap();
    let a = d.path().join("a.txt");
    std::fs::write(&a, "new").unwrap();
    std::fs::write(d.path().join("a.md"), "old").unwrap();
    let mut ar = args(&[&a], "md");
    ar.skip_existing = true;
    let s = run_convert(&engine(), &ar, &CancelToken::new()).unwrap();
    assert_eq!((s.skipped, s.converted), (1, 0));
    assert_eq!(std::fs::read_to_string(d.path().join("a.md")).unwrap(), "old");
    ar.skip_existing = false;
    ar.overwrite = true;
    run_convert(&engine(), &ar, &CancelToken::new()).unwrap();
    assert_eq!(std::fs::read_to_string(d.path().join("a.md")).unwrap(), "new");
}

#[test]
fn recursive_out_dir_preserves_structure() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("src");
    std::fs::create_dir_all(src.join("sub/deep")).unwrap();
    std::fs::write(src.join("top.txt"), "1").unwrap();
    std::fs::write(src.join("sub/deep/x.txt"), "2").unwrap();
    let out = d.path().join("out");
    let mut ar = args(&[&src], "md");
    ar.recursive = true;
    ar.out = Some(out.to_string_lossy().into());
    let s = run_convert(&engine(), &ar, &CancelToken::new()).unwrap();
    assert_eq!(s.converted, 2);
    assert!(out.join("top.md").exists());
    assert!(out.join("sub/deep/x.md").exists());

    // non-recursive: top level only
    let out2 = d.path().join("out2");
    let mut ar = args(&[&src], "md");
    ar.out = Some(out2.to_string_lossy().into());
    let s = run_convert(&engine(), &ar, &CancelToken::new()).unwrap();
    assert_eq!(s.converted, 1);
    assert!(!out2.join("sub").exists());
}

#[test]
fn same_stem_in_batch_gets_unique_names() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("p")).unwrap();
    std::fs::create_dir_all(d.path().join("q")).unwrap();
    std::fs::write(d.path().join("p/a.txt"), "p").unwrap();
    std::fs::write(d.path().join("q/a.txt"), "q").unwrap();
    let out = d.path().join("out");
    let mut ar = args(&[&d.path().join("p/a.txt"), &d.path().join("q/a.txt")], "md");
    ar.out = Some(out.to_string_lossy().into());
    let s = run_convert(&engine(), &ar, &CancelToken::new()).unwrap();
    assert_eq!(s.converted, 2);
    assert!(out.join("a.md").exists() && out.join("a (1).md").exists());
}

#[test]
fn glob_and_failures() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("a.txt"), "1").unwrap();
    std::fs::write(d.path().join("b.txt"), "2").unwrap();
    let pat = format!("{}/*.txt", d.path().display());
    let missing = d.path().join("nope.txt");
    let mut ar = args(&[], "md");
    ar.inputs = vec![pat, missing.to_string_lossy().into()];
    let s = run_convert(&engine(), &ar, &CancelToken::new()).unwrap();
    assert_eq!((s.converted, s.failed), (2, 1));
    assert_eq!(s.exit_code(), 1);
}

#[test]
fn no_route_is_a_failure_with_json() {
    let d = tempfile::tempdir().unwrap();
    let a = d.path().join("a.txt");
    std::fs::write(&a, "x").unwrap();
    let s = run_convert(&engine(), &args(&[&a], "png"), &CancelToken::new()).unwrap();
    assert_eq!(s.failed, 1);
    let j = s.results[0].to_json();
    assert_eq!(j["code"], "no_route");
    assert!(j["error"].is_string());
    let ok = run_convert(&engine(), &args(&[&a], "md"), &CancelToken::new()).unwrap();
    let j = ok.results[0].to_json();
    assert_eq!(j["status"], "ok");
    assert_eq!(j["to"], "md");
}

#[test]
fn two_arg_form_and_dry_run() {
    let d = tempfile::tempdir().unwrap();
    let a = d.path().join("a.txt");
    let b = d.path().join("renamed.md");
    std::fs::write(&a, "x").unwrap();
    let mut ar = args(&[&a, &b], "md");
    ar.to = None;
    run_convert(&engine(), &ar, &CancelToken::new()).unwrap();
    assert!(b.exists());

    let mut ar = args(&[&a], "md");
    ar.dry_run = true;
    ar.out = Some(d.path().join("o").to_string_lossy().into());
    let s = run_convert(&engine(), &ar, &CancelToken::new()).unwrap();
    assert_eq!(s.planned, 1);
    assert!(!d.path().join("o").exists());
    assert!(matches!(s.results[0].status, Status::Planned { .. }));
}

#[test]
fn missing_target_is_usage_error() {
    let mut ar = args(&[Path::new("a.txt")], "md");
    ar.to = None;
    let e = run_convert(&engine(), &ar, &CancelToken::new()).unwrap_err();
    assert!(e.downcast_ref::<refract_cli::UsageError>().is_some());
}

#[test]
fn cancelled_exit_code() {
    let d = tempfile::tempdir().unwrap();
    let a = d.path().join("a.txt");
    std::fs::write(&a, "x").unwrap();
    let c = CancelToken::new();
    c.cancel();
    let s = run_convert(&engine(), &args(&[&a], "md"), &c).unwrap();
    assert_eq!(s.exit_code(), 130);
    assert!(!d.path().join("a.md").exists());
}
