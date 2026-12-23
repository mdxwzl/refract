//! Installing external tools (Windows: via winget; Ghostscript from Artifex's GitHub releases. macOS: via Homebrew).

use refract_core::tools::BrewPackage;
use refract_core::{Error, Result, tools};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// Whether [`install_tool`] can install `key` on this machine without the user visiting a website.
pub fn can_install(key: &str) -> bool {
    if key == "bg-model" {
        return which_on_path("curl");
    }
    if cfg!(target_os = "macos") {
        return tools::info(key).is_some_and(|t| t.brew.is_some()) && brew_exe().is_some();
    }
    if !cfg!(windows) {
        return false;
    }
    match tools::info(key) {
        Some(t) if t.winget_id.is_some() => which_on_path("winget"),
        Some(t) if t.key == "gs" => which_on_path("curl") && which_on_path("powershell"),
        Some(t) if t.key == "gifsicle" || t.key == "whisper" => which_on_path("curl") && which_on_path("tar"),
        _ => false,
    }
}

/// Whether the system's package manager (winget, Homebrew) is there, so that tools can be installed with one click.
pub fn has_package_manager() -> bool {
    if cfg!(target_os = "macos") { brew_exe().is_some() } else { which_on_path("winget") }
}

fn which_on_path(name: &str) -> bool {
    find_on_path(name).is_some()
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    std::env::split_paths(&tools::search_path()).map(|d| d.join(&exe)).find(|p| p.is_file())
}

fn brew_exe() -> Option<PathBuf> {
    find_on_path("brew")
}

/// `brew <action> --formula|--cask <package>`, set up to run without questions.
fn brew_args(action: &str, package: BrewPackage) -> [&str; 3] {
    let kind = match package {
        BrewPackage::Formula(_) => "--formula",
        BrewPackage::Cask(_) => "--cask",
    };
    [action, kind, package.name()]
}

/// Run Homebrew and return its error output on failure.
pub(crate) fn run_brew(action: &str, package: BrewPackage) -> Result<()> {
    let brew = brew_exe().ok_or_else(|| Error::tool("Homebrew", "is not installed. Get it from https://brew.sh"))?;
    let out = tools::command(&brew)
        .args(brew_args(action, package))
        // Homebrew asks before it installs anything; the user has already agreed in Refract.
        .envs([("HOMEBREW_NO_ASK", "1"), ("NONINTERACTIVE", "1"), ("HOMEBREW_NO_ENV_HINTS", "1")])
        .env("HOMEBREW_NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Error::tool("Homebrew", format!("could not start brew ({e})")))?;
    if out.status.success() {
        return Ok(());
    }
    let mut tail = crate::tail_lines(&String::from_utf8_lossy(&out.stderr), 6);
    if tail.is_empty() {
        tail = crate::tail_lines(&String::from_utf8_lossy(&out.stdout), 6);
    }
    Err(Error::tool("Homebrew", if tail.is_empty() { format!("exited with {}", out.status) } else { tail }))
}

/// The Homebrew package that owns the installed tool; `None` when the user got it some other way.
pub(crate) fn brew_owner(key: &str) -> Option<BrewPackage> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let exe = std::fs::canonicalize(tools::find(key)?).ok()?;
    let prefix = brew_exe()?.parent()?.parent()?.to_path_buf();
    owned_by_brew(tools::info(key)?.brew?, &exe, &prefix)
}

/// Pure part of [`brew_owner`]: `exe` is the resolved executable, `prefix` is e.g. `/opt/homebrew`.
fn owned_by_brew(package: BrewPackage, exe: &Path, prefix: &Path) -> Option<BrewPackage> {
    match package {
        BrewPackage::Cask(name) => prefix.join("Caskroom").join(name).is_dir().then_some(package),
        BrewPackage::Formula(name) => {
            let cellar = prefix.join("Cellar");
            exe.starts_with(cellar.join(name)).then_some(package).or_else(|| {
                // the reduced build of the same tool (`ffmpeg` instead of `ffmpeg-full`)
                let plain = name.strip_suffix("-full")?;
                exe.starts_with(cellar.join(plain)).then_some(BrewPackage::Formula(plain))
            })
        }
    }
}

fn install_with_brew(info: &tools::ToolInfo) -> Result<String> {
    let package =
        info.brew.ok_or_else(|| Error::Unsupported(format!("install {} from {}", info.name, info.homepage)))?;
    let res = run_brew("install", package);
    tools::clear_cache();
    if tools::find(info.key).is_some() {
        return Ok(format!("Installed {}", info.name));
    }
    res?;
    Err(Error::tool(info.name, format!("Homebrew installed {}, but the program was not found", package.name())))
}

/// Install the tool with the given key (see [`refract_core::tools::TOOLS`]).
///
/// On Windows this runs `winget install --id <id> -e --silent ...`, on macOS `brew install ...`; on other
/// platforms it returns [`Error::Unsupported`] telling the user where to get it.
/// The caller is responsible for getting the user's approval first.
pub fn install_tool(key: &str) -> Result<String> {
    let info = tools::info(key).ok_or_else(|| Error::Unsupported(format!("unknown tool '{key}'")))?;
    if key == "bg-model" {
        return install_bg_model(&mut |_| {});
    }
    if cfg!(target_os = "macos") {
        return if info.key == "whisper" { install_whisper(&mut |_| {}) } else { install_with_brew(info) };
    }
    if !cfg!(windows) {
        return Err(Error::Unsupported(format!("install {} from {}", info.name, info.homepage)));
    }
    if info.key == "gs" {
        return install_ghostscript();
    }
    if info.key == "gifsicle" {
        return install_gifsicle();
    }
    if info.key == "whisper" {
        return install_whisper(&mut |_| {});
    }
    let Some(id) = info.winget_id else {
        return Err(Error::Unsupported(format!("install {} from {}", info.name, info.homepage)));
    };
    let args = winget_args(id);
    let out =
        tools::command(std::path::Path::new("winget")).args(&args).stdin(Stdio::null()).output().map_err(|e| {
            Error::tool("winget", format!("could not start winget ({e}). Install {} from {}", info.name, info.homepage))
        })?;
    tools::clear_cache();
    if !out.status.success() {
        // "Already installed / no newer version" also exits non-zero; treat a findable tool as success.
        if tools::find(key).is_some() {
            return Ok(format!("{} is already installed", info.name));
        }
        let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        let tail = crate::tail_lines(&text, 6);
        return Err(Error::tool("winget", if tail.is_empty() { format!("exited with {}", out.status) } else { tail }));
    }
    if tools::find(key).is_some() {
        Ok(format!("Installed {}", info.name))
    } else {
        Ok(format!("Installed {}. You may need to restart refract (or sign out and in) for it to be found", info.name))
    }
}

/// Ghostscript is not on winget: fetch the latest 64-bit installer from Artifex's official GitHub releases
/// and run it silently (it asks for elevation via UAC).
fn install_ghostscript() -> Result<String> {
    const API: &str = "https://api.github.com/repos/ArtifexSoftware/ghostpdl-downloads/releases/latest";
    let curl = |args: &[&str]| -> Result<Vec<u8>> {
        let out = tools::command(std::path::Path::new("curl"))
            .args(["-sSLf", "--retry", "2", "-H", "User-Agent: refract"])
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| Error::tool("curl", format!("could not start curl ({e})")))?;
        if !out.status.success() {
            return Err(Error::tool("curl", crate::tail_lines(&String::from_utf8_lossy(&out.stderr), 4)));
        }
        Ok(out.stdout)
    };
    let json = String::from_utf8_lossy(&curl(&[API])?).into_owned();
    let url = ghostscript_asset(&json)
        .ok_or_else(|| Error::tool("gs", "no Windows installer found in the latest Ghostscript release"))?;
    let setup = std::env::temp_dir().join("refract-ghostscript-setup.exe");
    let setup_s = setup.to_string_lossy().into_owned();
    curl(&["-o", &setup_s, &url])?;

    // The installer needs admin rights; Start-Process -Verb RunAs shows the UAC prompt.
    let script = format!(
        "$p = Start-Process -FilePath '{}' -ArgumentList '/S' -Verb RunAs -Wait -PassThru; exit $p.ExitCode",
        setup_s.replace('\'', "''")
    );
    let out = tools::command(std::path::Path::new("powershell"))
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Error::tool("powershell", format!("could not start the installer ({e})")))?;
    let _ = std::fs::remove_file(&setup);
    tools::clear_cache();
    if tools::find("gs").is_some() {
        return Ok("Installed Ghostscript".into());
    }
    let text = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let tail = crate::tail_lines(&text, 4);
    Err(Error::tool("gs", if tail.is_empty() { "the installer was cancelled or failed".to_string() } else { tail }))
}

const GIFSICLE_PAGE: &str = "https://eternallybored.org/misc/gifsicle/";

/// Gifsicle has no installer: download the official 64-bit Windows build (a zip) and unpack it into
/// refract's managed tools folder. No admin rights needed.
fn install_gifsicle() -> Result<String> {
    let curl = |args: &[&str]| -> Result<Vec<u8>> {
        let out = tools::command(std::path::Path::new("curl"))
            .args(["-sSLf", "--retry", "2", "-H", "User-Agent: refract"])
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| Error::tool("curl", format!("could not start curl ({e})")))?;
        if !out.status.success() {
            return Err(Error::tool("curl", crate::tail_lines(&String::from_utf8_lossy(&out.stderr), 4)));
        }
        Ok(out.stdout)
    };
    let html = String::from_utf8_lossy(&curl(&[GIFSICLE_PAGE])?).into_owned();
    let url = gifsicle_asset(&html, GIFSICLE_PAGE)
        .ok_or_else(|| Error::tool("gifsicle", "no 64-bit Windows build found on the download page"))?;
    let dest =
        tools::managed_dir().ok_or_else(|| Error::tool("gifsicle", "no data folder available"))?.join("gifsicle");
    let tmp = std::env::temp_dir().join(format!("refract-gifsicle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let zip = tmp.join("gifsicle.zip");
    let zip_s = zip.to_string_lossy().into_owned();
    let result = (|| -> Result<()> {
        curl(&["-o", &zip_s, &url])?;
        let out = tools::command(std::path::Path::new("tar"))
            .arg("-xf")
            .arg(&zip)
            .arg("-C")
            .arg(&tmp)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| Error::tool("tar", format!("could not unpack the download ({e})")))?;
        if !out.status.success() {
            return Err(Error::tool("tar", crate::tail_lines(&String::from_utf8_lossy(&out.stderr), 4)));
        }
        let exe = find_file(&tmp, "gifsicle.exe", 3)
            .ok_or_else(|| Error::tool("gifsicle", "gifsicle.exe is missing from the download"))?;
        std::fs::create_dir_all(&dest)?;
        std::fs::copy(&exe, dest.join("gifsicle.exe"))?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result?;
    tools::clear_cache();
    Ok("Installed Gifsicle".into())
}

/// The u2netp salient-object model (4.7 MB, MIT licensed code, Apache-2.0 weights) from the rembg releases.
pub const BG_MODEL_URL: &str = "https://github.com/danielgatis/rembg/releases/download/v0.0.0/u2netp.onnx";
const BG_MODEL_SIZE: u64 = 4_574_861;

/// Download the background removal model into `<tools>/bg-model/u2netp.onnx`. `progress` receives 0.0..=1.0.
pub fn install_bg_model(progress: &mut dyn FnMut(f32)) -> Result<String> {
    if tools::find("bg-model").is_some() {
        return Ok("The background removal model is already installed".into());
    }
    let dir = tools::managed_dir().ok_or_else(|| Error::tool("bg-model", "no data folder available"))?.join("bg-model");
    std::fs::create_dir_all(&dir)?;
    let target = dir.join("u2netp.onnx");
    let part = dir.join("u2netp.onnx.part");
    let _ = std::fs::remove_file(&part);
    let part_s = part.to_string_lossy().into_owned();
    let mut cmd = curl_args(&["-o", &part_s, BG_MODEL_URL]);
    cmd.stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| Error::tool("curl", format!("could not start curl ({e})")))?;
    let mut stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = stderr.as_mut() {
            let _ = std::io::Read::read_to_string(e, &mut s);
        }
        s
    });
    let status = loop {
        match child.try_wait()? {
            Some(s) => break s,
            None => {
                let got = std::fs::metadata(&part).map_or(0, |m| m.len());
                progress((got as f64 / BG_MODEL_SIZE as f64).min(0.99) as f32);
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
        }
    };
    let err = reader.join().unwrap_or_default();
    let size = std::fs::metadata(&part).map_or(0, |m| m.len());
    if !status.success() || size < 1_000_000 {
        let _ = std::fs::remove_file(&part);
        return Err(Error::tool("curl", crate::tail_lines(&err, 4)));
    }
    std::fs::rename(&part, &target)?;
    tools::clear_cache();
    progress(1.0);
    Ok("Installed the background removal model".into())
}

const WHISPER_RELEASES: &str = "https://api.github.com/repos/ggml-org/whisper.cpp/releases?per_page=15";

/// The model download URL on Hugging Face.
fn whisper_model_url(name: &str) -> String {
    format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{name}.bin")
}

/// Picks the CPU build (`whisper-bin-x64.zip`) from the newest release that has one. The `latest` release often
/// has no binaries attached (they are built per-commit), so the list of releases is scanned newest first.
fn whisper_asset(json: &str) -> Option<String> {
    json.split("\"browser_download_url\"").skip(1).find_map(|rest| {
        let start = rest.find('"')? + 1;
        let end = start + rest[start..].find('"')?;
        let url = &rest[start..end];
        url.ends_with("/whisper-bin-x64.zip").then(|| url.to_string())
    })
}

fn curl_args(extra: &[&str]) -> std::process::Command {
    let mut c = tools::command(std::path::Path::new("curl"));
    c.args(["-sSLf", "--retry", "2", "-H", "User-Agent: refract"]).args(extra).stdin(Stdio::null());
    c
}

/// Install whisper.cpp (Windows: the CPU build into refract's tools folder; macOS: from Homebrew) and the default model.
/// `progress` receives 0.0..=1.0 over the whole installation.
pub fn install_whisper(progress: &mut dyn FnMut(f32)) -> Result<String> {
    if cfg!(target_os = "macos") {
        progress(0.02);
        if let Some(info) = tools::info("whisper") {
            install_with_brew(info)?;
        }
    } else if cfg!(windows) {
        download_whisper(progress)?;
    } else {
        return Err(Error::Unsupported("install whisper.cpp from https://github.com/ggml-org/whisper.cpp".into()));
    }
    progress(0.15);
    if !crate::whisper::model_installed(crate::whisper::DEFAULT_MODEL) {
        install_whisper_model(crate::whisper::DEFAULT_MODEL, &mut |f| progress(0.15 + 0.85 * f))?;
    }
    progress(1.0);
    Ok(format!("Installed Whisper with the {} model", crate::whisper::DEFAULT_MODEL))
}

/// Download the Windows CPU build of whisper.cpp into refract's tools folder.
fn download_whisper(progress: &mut dyn FnMut(f32)) -> Result<()> {
    let run = |mut c: std::process::Command| -> Result<Vec<u8>> {
        let out =
            c.output().map_err(|e| Error::tool("curl", format!("could not start curl ({e}). Is it installed?")))?;
        if !out.status.success() {
            return Err(Error::tool("curl", crate::tail_lines(&String::from_utf8_lossy(&out.stderr), 4)));
        }
        Ok(out.stdout)
    };
    let json = String::from_utf8_lossy(&run(curl_args(&[WHISPER_RELEASES]))?).into_owned();
    let url = whisper_asset(&json)
        .ok_or_else(|| Error::tool("whisper", "no Windows build (whisper-bin-x64.zip) found in the recent releases"))?;
    let dest = tools::managed_dir().ok_or_else(|| Error::tool("whisper", "no data folder available"))?.join("whisper");
    let tmp = std::env::temp_dir().join(format!("refract-whisper-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let result = (|| -> Result<()> {
        let zip = tmp.join("whisper.zip");
        progress(0.02);
        let zip_s = zip.to_string_lossy().into_owned();
        run(curl_args(&["-o", &zip_s, &url]))?;
        progress(0.1);
        let unpacked = tmp.join("x");
        std::fs::create_dir_all(&unpacked)?;
        let mut tar = tools::command(std::path::Path::new("tar"));
        tar.arg("-xf").arg(&zip).arg("-C").arg(&unpacked).stdin(Stdio::null());
        let out = tar.output().map_err(|e| Error::tool("tar", format!("could not unpack the download ({e})")))?;
        if !out.status.success() {
            return Err(Error::tool("tar", crate::tail_lines(&String::from_utf8_lossy(&out.stderr), 4)));
        }
        let cli = find_file(&unpacked, "whisper-cli.exe", 3)
            .ok_or_else(|| Error::tool("whisper", "whisper-cli.exe is missing from the download"))?;
        // The exe needs the DLLs next to it, so move the whole folder.
        let src = cli.parent().unwrap_or(&unpacked).to_path_buf();
        std::fs::create_dir_all(&dest)?;
        for e in std::fs::read_dir(&src)?.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            let keep = p.is_file() && (name.ends_with(".dll") || name == "whisper-cli.exe");
            if keep {
                std::fs::copy(&p, dest.join(e.file_name()))?;
            }
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result?;
    tools::clear_cache();
    Ok(())
}

/// Download one ggml model (`tiny`, `base`, `small`, `medium`) into `<tools>/whisper/models/`.
/// `progress` receives 0.0..=1.0 (estimated from the file size on disk).
pub fn install_whisper_model(name: &str, progress: &mut dyn FnMut(f32)) -> Result<String> {
    let Some(&(_, expected)) = crate::whisper::MODELS.iter().find(|(n, _)| *n == name) else {
        return Err(Error::Unsupported(format!("unknown Whisper model '{name}' (tiny, base, small, medium)")));
    };
    let dir = crate::whisper::models_dir().ok_or_else(|| Error::tool("whisper", "no data folder available"))?;
    std::fs::create_dir_all(&dir)?;
    let target = dir.join(format!("ggml-{name}.bin"));
    if crate::whisper::model_installed(name) {
        return Ok(format!("The {name} model is already installed"));
    }
    let part = dir.join(format!("ggml-{name}.bin.part"));
    let _ = std::fs::remove_file(&part);
    let part_s = part.to_string_lossy().into_owned();
    let mut cmd = curl_args(&["-o", &part_s, &whisper_model_url(name)]);
    cmd.stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| Error::tool("curl", format!("could not start curl ({e})")))?;
    let mut stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = stderr.as_mut() {
            let _ = std::io::Read::read_to_string(e, &mut s);
        }
        s
    });
    let status = loop {
        match child.try_wait()? {
            Some(s) => break s,
            None => {
                let got = std::fs::metadata(&part).map_or(0, |m| m.len());
                progress((got as f64 / expected as f64).min(0.99) as f32);
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        }
    };
    let err = reader.join().unwrap_or_default();
    if !status.success() {
        let _ = std::fs::remove_file(&part);
        return Err(Error::tool("curl", crate::tail_lines(&err, 4)));
    }
    std::fs::rename(&part, &target)?;
    progress(1.0);
    Ok(format!("Installed the {name} model"))
}

fn find_file(dir: &std::path::Path, name: &str, depth: u32) -> Option<std::path::PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_file() && p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name)) {
            return Some(p);
        }
        if depth > 0
            && p.is_dir()
            && let Some(f) = find_file(&p, name, depth - 1)
        {
            return Some(f);
        }
    }
    None
}

/// Picks the newest `gifsicle-X.Y-win64.zip` link from the download page and makes it absolute.
fn gifsicle_asset(html: &str, base: &str) -> Option<String> {
    let mut best: Option<(Vec<u32>, String)> = None;
    for part in html.split("href=\"").skip(1) {
        let href = &part[..part.find('"')?];
        let file = href.rsplit('/').next().unwrap_or(href);
        let Some(ver) = file.strip_prefix("gifsicle-").and_then(|r| r.strip_suffix("-win64.zip")) else { continue };
        let key: Option<Vec<u32>> = ver.split('.').map(|n| n.parse().ok()).collect();
        let Some(key) = key else { continue };
        if best.as_ref().is_none_or(|(b, _)| key > *b) {
            best = Some((key, href.to_string()));
        }
    }
    let (_, href) = best?;
    Some(if href.starts_with("http") {
        href
    } else {
        format!("{}/{}", base.trim_end_matches('/'), href.trim_start_matches('/'))
    })
}

/// Picks the `gsNNNNNw64.exe` download URL from a GitHub release JSON document.
fn ghostscript_asset(json: &str) -> Option<String> {
    json.split("\"browser_download_url\"").skip(1).find_map(|rest| {
        let start = rest.find('"')? + 1;
        let end = start + rest[start..].find('"')?;
        let url = &rest[start..end];
        let file = url.rsplit('/').next()?;
        let ok = file.starts_with("gs")
            && file.ends_with("w64.exe")
            && file[2..file.len() - 7].chars().all(|c| c.is_ascii_digit());
        ok.then(|| url.to_string())
    })
}

fn winget_args(id: &str) -> Vec<String> {
    ["install", "--id", id, "-e", "--silent", "--accept-package-agreements", "--accept-source-agreements"]
        .iter()
        .map(std::string::ToString::to_string)
        .collect()
}

/// How a tool can be removed again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Removal {
    /// Lives in Refract's own tools folder: removing deletes that folder.
    Managed,
    /// Installed as a Windows program: removed with `winget uninstall`.
    Winget,
    /// Installed with Homebrew: removed with `brew uninstall`.
    Brew,
    /// None of these: the user removes it the way they installed it.
    Manual,
}

/// The tool's own folder inside Refract's tools folder, if it lives there.
fn managed_folder(key: &str) -> Option<std::path::PathBuf> {
    let base = tools::managed_dir()?;
    let dir = base.join(key);
    let exe = tools::find(key)?;
    exe.starts_with(&dir).then_some(dir)
}

/// How [`uninstall_tool`] would remove `key` (only meaningful when the tool is installed).
pub fn removal(key: &str) -> Removal {
    if managed_folder(key).is_some() {
        Removal::Managed
    } else if cfg!(windows) && tools::info(key).and_then(|t| t.winget_id).is_some() && which_on_path("winget") {
        Removal::Winget
    } else if brew_owner(key).is_some() {
        Removal::Brew
    } else {
        Removal::Manual
    }
}

/// The folder a tool is installed in, for showing its size: the managed folder, or the program folder around the
/// executable (`…/LibreOffice/program/soffice.exe` → `…/LibreOffice`). `None` when that would be a shared folder.
fn install_root(key: &str) -> Option<std::path::PathBuf> {
    if let Some(dir) = managed_folder(key) {
        return Some(dir);
    }
    // winget puts shims in a shared Links folder: follow them to the real file
    let exe = std::fs::canonicalize(tools::find(key)?).ok()?;
    // macOS apps are folders: `/Applications/LibreOffice.app/Contents/MacOS/soffice`
    if let Some(app) = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")) {
        return Some(app.to_path_buf());
    }
    let mut dir = exe.parent()?.to_path_buf();
    let name = dir.file_name()?.to_string_lossy().to_ascii_lowercase();
    if name == "bin" || name == "program" {
        dir = dir.parent()?.to_path_buf();
    }
    let lower = dir.to_string_lossy().to_ascii_lowercase();
    let shared =
        ["\\windows", "\\system32", "\\links", "\\.cargo\\bin", "\\scoop\\shims"].iter().any(|s| lower.contains(s));
    let shared = shared || SHARED_UNIX_DIRS.iter().any(|d| dir == Path::new(d));
    // too close to a drive or user root to be a program's own folder
    (!shared && dir.components().count() >= 3).then_some(dir)
}

/// Install prefixes that many programs share.
const SHARED_UNIX_DIRS: [&str; 4] = ["/opt/homebrew", "/usr/local", "/opt/local", "/usr/lib"];

/// Bytes a tool takes on disk, if its folder can be told apart from shared ones.
pub fn tool_size(key: &str) -> Option<u64> {
    fn walk(dir: &std::path::Path) -> u64 {
        let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
        rd.flatten()
            .map(|e| match e.file_type() {
                Ok(t) if t.is_dir() => walk(&e.path()),
                Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
                _ => 0,
            })
            .sum()
    }
    install_root(key).map(|d| walk(&d))
}

/// `remove_dir_all`, falling back to deleting file by file: on some Windows setups (virtualised app data folders)
/// the bulk delete fails with "reparse point" errors while plain file deletes work.
fn remove_tree(dir: &std::path::Path) -> std::io::Result<()> {
    if std::fs::remove_dir_all(dir).is_ok() || !dir.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(dir)?.flatten() {
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            remove_tree(&path)?;
        } else {
            std::fs::remove_file(&path)?;
        }
    }
    std::fs::remove_dir(dir)
}

/// Remove an installed tool. Managed tools lose their folder; winget and Homebrew packages are uninstalled silently.
pub fn uninstall_tool(key: &str) -> Result<String> {
    let info = tools::info(key).ok_or_else(|| Error::tool(key, "unknown tool"))?;
    match removal(key) {
        Removal::Managed => {
            let dir = managed_folder(key).ok_or_else(|| Error::tool(info.name, "not installed"))?;
            remove_tree(&dir)
                .map_err(|e| Error::tool(info.name, format!("could not delete {} ({e})", dir.display())))?;
        }
        Removal::Winget => {
            let id = info.winget_id.unwrap_or_default();
            let out = tools::command(std::path::Path::new("winget"))
                .args(["uninstall", "--id", id, "-e", "--silent", "--accept-source-agreements"])
                .stdin(Stdio::null())
                .output()
                .map_err(|e| Error::tool("winget", format!("could not start winget ({e})")))?;
            if !out.status.success() {
                let tail = crate::tail_lines(&String::from_utf8_lossy(&out.stdout), 4);
                return Err(Error::tool(
                    "winget",
                    if tail.is_empty() { format!("exited with {}", out.status) } else { tail },
                ));
            }
        }
        Removal::Brew => {
            let package = brew_owner(key).ok_or_else(|| Error::tool(info.name, "not installed with Homebrew"))?;
            run_brew("uninstall", package)?;
        }
        Removal::Manual => {
            let how = if cfg!(windows) {
                "remove it in Windows Settings → Apps"
            } else {
                "remove it the way you installed it"
            };
            return Err(Error::tool(info.name, how));
        }
    }
    tools::clear_cache();
    Ok(format!("{} removed", info.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_tool_is_an_error() {
        assert!(install_tool("no-such-tool").is_err());
    }

    #[test]
    fn brew_commands() {
        assert_eq!(brew_args("install", BrewPackage::Formula("gifsicle")), ["install", "--formula", "gifsicle"]);
        assert_eq!(brew_args("uninstall", BrewPackage::Cask("calibre")), ["uninstall", "--cask", "calibre"]);
    }

    #[test]
    fn brew_only_owns_what_is_in_its_cellar() {
        let prefix = Path::new("/opt/homebrew");
        let full = BrewPackage::Formula("ffmpeg-full");
        let owner = |exe: &str| owned_by_brew(full, Path::new(exe), prefix);
        assert_eq!(owner("/opt/homebrew/Cellar/ffmpeg-full/9.1/bin/ffmpeg"), Some(full));
        assert_eq!(owner("/opt/homebrew/Cellar/ffmpeg/9.1/bin/ffmpeg"), Some(BrewPackage::Formula("ffmpeg")));
        assert_eq!(owner("/usr/local/bin/ffmpeg"), None);
        let dir = tempfile::tempdir().unwrap();
        let app = Path::new("/Applications/calibre.app/Contents/MacOS/ebook-convert");
        assert_eq!(owned_by_brew(BrewPackage::Cask("calibre"), app, dir.path()), None);
        std::fs::create_dir_all(dir.path().join("Caskroom/calibre")).unwrap();
        assert!(owned_by_brew(BrewPackage::Cask("calibre"), app, dir.path()).is_some());
    }

    #[test]
    fn picks_the_64_bit_ghostscript_installer() {
        let json = r#"{"assets":[{"name":"gs10060w32.exe","browser_download_url":"https://github.com/x/gs10060w32.exe"},
            {"name":"ghostpdl-10.06.0.tar.gz","browser_download_url":"https://github.com/x/ghostpdl-10.06.0.tar.gz"},
            {"name":"gs10060w64.exe","browser_download_url": "https://github.com/x/gs10060w64.exe"}]}"#;
        assert_eq!(ghostscript_asset(json).as_deref(), Some("https://github.com/x/gs10060w64.exe"));
        assert_eq!(ghostscript_asset("{}"), None);
    }

    #[test]
    fn picks_the_newest_gifsicle_64_bit_zip() {
        let html = r#"<a href="releases/gifsicle-1.95-win64.zip">a</a><a href="releases/gifsicle-1.97-win32.zip">b</a>
            <a href="releases/gifsicle-1.97-win64.zip">c</a><a href="releases/gifsicle-1.9-win64.zip">d</a>"#;
        assert_eq!(
            gifsicle_asset(html, GIFSICLE_PAGE).as_deref(),
            Some("https://eternallybored.org/misc/gifsicle/releases/gifsicle-1.97-win64.zip")
        );
        assert_eq!(gifsicle_asset("<a href=\"x.zip\">", GIFSICLE_PAGE), None);
    }

    #[test]
    fn picks_the_whisper_cpu_zip_from_the_newest_release_that_has_one() {
        let json = r#"[{"tag_name":"v1.9.6","assets":[]},{"assets":[
            {"browser_download_url":"https://github.com/x/b5907/whisper-bin-Win32.zip"},
            {"browser_download_url":"https://github.com/x/b5907/whisper-bin-x64.zip"}]},
            {"assets":[{"browser_download_url":"https://github.com/x/b5454/whisper-bin-x64.zip"}]}]"#;
        assert_eq!(whisper_asset(json).as_deref(), Some("https://github.com/x/b5907/whisper-bin-x64.zip"));
        assert_eq!(whisper_asset("[]"), None);
        assert!(whisper_model_url("small").ends_with("/resolve/main/ggml-small.bin"));
    }

    #[test]
    fn winget_command_line() {
        let a = winget_args("Gyan.FFmpeg");
        assert_eq!(&a[..3], ["install", "--id", "Gyan.FFmpeg"]);
        assert!(a.contains(&"--accept-source-agreements".to_string()));
    }
}
