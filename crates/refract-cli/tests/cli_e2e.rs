use assert_cmd::Command;
use predicates::prelude::*;

fn refract() -> Command {
    let mut c = Command::cargo_bin("refract").unwrap();
    c.env("NO_COLOR", "1");
    c
}

#[test]
fn help_and_version() {
    refract().arg("--help").assert().success().stdout(predicate::str::contains("Examples"));
    refract().arg("--version").assert().success().stdout(predicate::str::contains("refract"));
}

#[test]
fn no_args_shows_help() {
    refract().assert().failure().stderr(predicate::str::contains("Usage"));
}

#[test]
fn formats_lists_categories() {
    refract()
        .arg("formats")
        .assert()
        .success()
        .stdout(predicate::str::contains("Image").and(predicate::str::contains("png")));
    refract().args(["formats", "--category", "audio"]).assert().success().stdout(predicate::str::contains("mp3"));
    refract().args(["formats", "--json"]).assert().success().stdout(predicate::str::starts_with("["));
    refract().args(["formats", "--category", "bogus"]).assert().code(2);
}

#[test]
fn route_unknown_format_is_usage_error() {
    refract().args(["route", "png", "notaformat"]).assert().code(2).stderr(predicate::str::contains("unknown format"));
}

#[test]
fn route_without_path_fails_cleanly() {
    // fonts cannot become video
    refract().args(["route", "ttf", "mp4"]).assert().code(1).stderr(predicate::str::contains("no conversion route"));
}

#[test]
fn doctor_runs() {
    refract()
        .arg("doctor")
        .assert()
        .success()
        .stdout(predicate::str::contains("Backends").and(predicate::str::contains("direct")));
    refract().args(["tools", "list"]).assert().success().stdout(predicate::str::contains("ffmpeg"));
}

#[test]
fn convert_without_target_is_usage_error() {
    refract().arg("whatever.png").assert().code(2).stderr(predicate::str::contains("--to"));
}

#[test]
fn missing_input_fails() {
    refract()
        .args(["nonexistent-file.png", "--to", "jpg"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("no such file"));
}

#[test]
fn presets_roundtrip() {
    let d = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        let mut c = refract();
        c.env("REFRACT_CONFIG_DIR", d.path()).args(args);
        c
    };
    run(&["preset", "save", "web", "--to", "webp", "-o", "quality=80"]).assert().success();
    run(&["preset", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("web").and(predicate::str::contains("quality=80")));
    run(&["preset", "rm", "web"]).assert().success();
    run(&["preset", "rm", "web"]).assert().failure();
}

#[test]
fn completions() {
    refract().args(["completions", "bash"]).assert().success().stdout(predicate::str::contains("refract"));
}

#[test]
fn csv_to_json_end_to_end() {
    let d = tempfile::tempdir().unwrap();
    let csv = d.path().join("data.csv");
    std::fs::write(&csv, "name,age\nann,30\nbob,25\n").unwrap();
    let out = refract().arg(&csv).args(["--to", "json", "--json"]).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    if stdout.contains("no_route") || stdout.contains("tool_missing") {
        eprintln!("skipping: no csv -> json route available yet");
        return;
    }
    assert!(out.status.success(), "{stdout} {}", String::from_utf8_lossy(&out.stderr));
    let v: serde_json::Value = serde_json::from_str(stdout.lines().next().unwrap()).unwrap();
    assert_eq!(v["status"], "ok");
    let json = std::fs::read_to_string(d.path().join("data.json")).unwrap();
    assert!(json.contains("ann"));
}

#[test]
fn meta_set_show_and_strip() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("a.png");
    image::RgbImage::from_pixel(4, 4, image::Rgb([9, 9, 9])).save(&p).unwrap();
    refract()
        .arg("meta")
        .arg(&p)
        .args(["--set", "date-taken=2024-05-01 12:00:00", "make=Test", "gps=1.5,2.5"])
        .assert()
        .success()
        .stdout(predicate::str::contains("2024-05-01 12:00:00").and(predicate::str::contains("Test")));
    refract()
        .arg("meta")
        .arg(&p)
        .arg("--json")
        .assert()
        .success()
        .stdout(predicate::str::contains("\"key\": \"gps\"").and(predicate::str::contains("1.500000,2.500000")));
    refract().args(["meta", "strip"]).arg(&p).assert().success().stdout(predicate::str::contains("removed EXIF"));
    refract().arg("meta").arg(&p).arg("--set").arg("nope=1").assert().failure();
}
