//! Installing external tools (Windows: via winget; Ghostscript from Artifex's GitHub releases).

use refract_core::{Error, Result, tools};
use std::process::Stdio;

/// Whether [`install_tool`] can install `key` on this machine without the user visiting a website.
pub fn can_install(key: &str) -> bool {
    if !cfg!(windows) {
        return false;
    }
    match tools::info(key) {
        Some(t) if t.winget_id.is_some() => which_on_path("winget"),
        Some(t) if t.key == "gs" => which_on_path("curl") && which_on_path("powershell"),
        _ => false,
    }
}

fn which_on_path(name: &str) -> bool {
    let exe = format!("{name}.exe");
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(&exe).is_file()))
}

/// Install the tool with the given key (see [`refract_core::tools::TOOLS`]).
///
/// On Windows this runs `winget install --id <id> -e --silent ...`; on other
/// platforms it returns [`Error::Unsupported`] telling the user where to get it.
/// The caller is responsible for getting the user's approval first.
pub fn install_tool(key: &str) -> Result<String> {
    let info = tools::info(key).ok_or_else(|| Error::Unsupported(format!("unknown tool '{key}'")))?;
    if !cfg!(windows) {
        return Err(Error::Unsupported(format!("install {} from {}", info.name, info.homepage)));
    }
    if info.key == "gs" {
        return install_ghostscript();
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
        .map(|s| s.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_tool_is_an_error() {
        assert!(install_tool("no-such-tool").is_err());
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
    fn winget_command_line() {
        let a = winget_args("Gyan.FFmpeg");
        assert_eq!(&a[..3], ["install", "--id", "Gyan.FFmpeg"]);
        assert!(a.contains(&"--accept-source-agreements".to_string()));
    }
}
