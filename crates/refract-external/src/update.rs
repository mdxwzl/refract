//! Keeping things current: yt-dlp self-update (it goes stale quickly) and the app's own release check.

use refract_core::{CancelToken, Error, Result, tools};
use std::process::Stdio;

const REPO_API: &str = "https://api.github.com/repos/mdxwzl/refract/releases/latest";

/// File a release must contain before this platform announces it. The `.dmg` is attached after the release is
/// published and can be missing when the macOS build failed; the Windows installer is there from the start.
const REQUIRED_ASSET: Option<&str> = if cfg!(target_os = "macos") { Some(".dmg") } else { None };

/// Is this yt-dlp a winget install (then winget has to update it)?
fn is_winget_install(path: &std::path::Path) -> bool {
    path.to_string_lossy().to_ascii_lowercase().contains("winget")
}

/// Update yt-dlp in place: `yt-dlp -U` for standalone executables (including the one Refract installed), or
/// `winget upgrade` / `brew upgrade` when a package manager owns the install. Returns a short message for the user.
pub fn update_ytdlp(cancel: &CancelToken) -> Result<String> {
    let exe = tools::find("yt-dlp")
        .ok_or_else(|| Error::tool("yt-dlp", format!("is not installed. {}", tools::install_hint("yt-dlp"))))?;
    let before = tools::version("yt-dlp");
    if cfg!(windows) && is_winget_install(&exe) {
        let mut cmd = tools::command(std::path::Path::new("winget"));
        cmd.args(["upgrade", "--id", "yt-dlp.yt-dlp", "-e", "--silent", "--accept-package-agreements"])
            .arg("--accept-source-agreements")
            .stdin(Stdio::null());
        match tools::run("winget", cmd, cancel) {
            Ok(_) => {}
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            // "No newer version" exits non-zero; the stderr/stdout tail then says so.
            Err(Error::Tool { message, .. })
                if message.to_ascii_lowercase().contains("no available upgrade")
                    || message.to_ascii_lowercase().contains("no newer") => {}
            Err(e) => return Err(e),
        }
    } else if let Some(package) = crate::install::brew_owner("yt-dlp") {
        crate::install::run_brew("upgrade", package)?;
    } else {
        let mut cmd = tools::command(&exe);
        cmd.env("PYTHONIOENCODING", "utf-8").arg("-U");
        tools::run("yt-dlp", cmd, cancel)?;
    }
    tools::clear_cache();
    let after = tools::version("yt-dlp");
    Ok(match (before, after) {
        (Some(b), Some(a)) if a != b => format!("yt-dlp updated from {b} to {a}"),
        (_, Some(a)) => format!("yt-dlp is up to date ({a})"),
        _ => "yt-dlp updated".to_string(),
    })
}

/// A newer Refract release.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AppUpdate {
    /// Version without the leading `v`.
    pub version: String,
    /// Release page.
    pub url: String,
    /// The release has signed update data, so the app can install it by itself.
    pub installable: bool,
}

/// Numeric parts of `v1.2.3-beta` -> [1, 2, 3].
fn version_key(v: &str) -> Vec<u64> {
    v.trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()
        .unwrap_or("")
        .split('.')
        .map(|n| n.parse().unwrap_or(0))
        .collect()
}

/// Is `latest` newer than `current`?
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (mut a, mut b) = (version_key(latest), version_key(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// Does the release contain a file with this ending?
fn has_asset(release: &serde_json::Value, suffix: &str) -> bool {
    release["assets"]
        .as_array()
        .is_some_and(|assets| assets.iter().filter_map(|a| a["name"].as_str()).any(|name| name.ends_with(suffix)))
}

/// Interpret the GitHub "latest release" response. Anything but a 200 (no releases yet, rate limit) means "nothing",
/// and so does a release without the `required_asset`.
fn parse_release(status: u32, body: &str, current: &str, required_asset: Option<&str>) -> Option<AppUpdate> {
    if status != 200 {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    if v["draft"].as_bool() == Some(true) || v["prerelease"].as_bool() == Some(true) {
        return None;
    }
    if required_asset.is_some_and(|suffix| !has_asset(&v, suffix)) {
        return None;
    }
    let tag = v["tag_name"].as_str()?;
    let url = v["html_url"].as_str()?;
    is_newer(tag, current).then(|| AppUpdate {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        url: url.to_string(),
        installable: has_asset(&v, "latest.json"),
    })
}

/// Ask GitHub for the latest Refract release. `Ok(None)` when up to date, when there is no release (404) or when it
/// has no download for this platform.
/// Network errors are returned so a manual "Check now" can say so.
pub fn check_app_update(current: &str) -> Result<Option<AppUpdate>> {
    let out = tools::command(std::path::Path::new("curl"))
        .args(["-sSL", "--max-time", "15", "-H", "User-Agent: refract", "-H", "Accept: application/vnd.github+json"])
        .args(["-w", "\n%{http_code}", REPO_API])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| Error::other(format!("could not start curl ({e})")))?;
    if !out.status.success() {
        return Err(Error::other(crate::tail_lines(&String::from_utf8_lossy(&out.stderr), 2)));
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let (body, code) = text.rsplit_once('\n').unwrap_or(("", "0"));
    Ok(parse_release(code.trim().parse().unwrap_or(0), body, current, REQUIRED_ASSET))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.4.0", "0.3.0"));
        assert!(is_newer("0.3.1", "0.3"));
        assert!(!is_newer("v0.3.0", "0.3.0"));
        assert!(!is_newer("0.2.9", "0.3.0"));
        assert!(is_newer("1.0.0", "0.99.9"));
    }

    #[test]
    fn release_parsing_is_silent_on_errors() {
        let body = r#"{"tag_name":"v0.4.0","html_url":"https://github.com/x/y/releases/tag/v0.4.0"}"#;
        let u = parse_release(200, body, "0.3.0", None).unwrap();
        assert_eq!(u.version, "0.4.0");
        assert!(parse_release(200, body, "0.4.0", None).is_none());
        assert!(parse_release(404, r#"{"message":"Not Found"}"#, "0.3.0", None).is_none());
        assert!(parse_release(200, "garbage", "0.3.0", None).is_none());
    }

    #[test]
    fn release_needs_the_required_asset() {
        let release = |assets: &str| format!(r#"{{"tag_name":"v0.4.0","html_url":"https://x/v0.4.0"{assets}}}"#);
        let windows_only = release(r#","assets":[{"name":"Refract_0.4.0_x64-setup.exe"}]"#);
        let both =
            release(r#","assets":[{"name":"Refract_0.4.0_x64-setup.exe"},{"name":"Refract_0.4.0_aarch64.dmg"}]"#);

        assert!(!parse_release(200, &windows_only, "0.3.0", None).unwrap().installable);
        let signed = release(r#","assets":[{"name":"Refract_0.4.0_x64-setup.exe"},{"name":"latest.json"}]"#);
        assert!(parse_release(200, &signed, "0.3.0", None).unwrap().installable);
        assert!(parse_release(200, &windows_only, "0.3.0", Some(".dmg")).is_none());
        assert!(parse_release(200, &release(r#","assets":[]"#), "0.3.0", Some(".dmg")).is_none());
        assert!(parse_release(200, &release(""), "0.3.0", Some(".dmg")).is_none());
        assert_eq!(parse_release(200, &both, "0.3.0", Some(".dmg")).unwrap().version, "0.4.0");
        assert!(parse_release(200, &both, "0.4.0", Some(".dmg")).is_none());
    }

    #[test]
    fn detects_winget_installs() {
        assert!(is_winget_install(std::path::Path::new(r"C:\Users\a\AppData\Local\Microsoft\WinGet\Links\yt-dlp.exe")));
        assert!(!is_winget_install(std::path::Path::new(
            r"C:\Users\a\AppData\Roaming\refract\tools\yt-dlp\yt-dlp.exe"
        )));
    }
}
