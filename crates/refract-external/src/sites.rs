//! Sites yt-dlp can download from, from its own extractor list (cached per yt-dlp version), plus a
//! fast offline "is this URL supported?" check by host.

use refract_core::{CancelToken, Error, Result, tools};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::tool_path;

const TOOL: &str = "yt-dlp";

/// One supported site (an extractor family, e.g. `youtube` covers `youtube:tab`, `youtube:clip`, ...).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Site {
    /// yt-dlp extractor name (family), e.g. `TikTok`.
    pub id: String,
    /// Display name (same as the id unless yt-dlp offers a nicer one).
    pub name: String,
}

#[derive(Serialize, Deserialize)]
struct Cache {
    version: String,
    /// Size and modified time of the yt-dlp executable: lets a warm start skip running `yt-dlp --version`.
    #[serde(default)]
    fingerprint: String,
    sites: Vec<Site>,
}

/// Turn the output of `yt-dlp --list-extractors` into a clean, deduplicated, sorted list: broken, generic and
/// test extractors are dropped and sub-extractors (`youtube:tab`) fold into their family.
pub fn parse_extractors(text: &str) -> Vec<Site> {
    let mut seen = std::collections::HashSet::new();
    let mut sites = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.contains("(CURRENTLY BROKEN)") {
            continue;
        }
        let base = line.split(':').next().unwrap_or(line).trim();
        let lower = base.to_ascii_lowercase();
        if base.is_empty() || lower == "generic" || lower == "testurl" {
            continue;
        }
        if seen.insert(lower) {
            sites.push(Site { id: base.to_string(), name: base.to_string() });
        }
    }
    sites.sort_by_key(|s| s.name.to_ascii_lowercase());
    sites
}

fn cache_path() -> Option<PathBuf> {
    tools::data_dir().map(|d| d.join("cache").join("sites.json"))
}

fn ytdlp_version() -> Result<String> {
    let exe = tool_path(TOOL)?;
    let mut cmd = tools::command(&exe);
    cmd.arg("--version");
    let out = tools::run(TOOL, cmd, &CancelToken::new())?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn fingerprint(exe: &std::path::Path) -> String {
    let Ok(m) = std::fs::metadata(exe) else { return String::new() };
    let secs = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    format!("{}:{}", m.len(), secs)
}

/// All sites yt-dlp supports. The list is cached in Refract's data dir, keyed by the yt-dlp version.
pub fn supported_sites() -> Result<Vec<Site>> {
    let exe = tool_path(TOOL)?;
    let print = fingerprint(&exe);
    let path = cache_path();
    let cached: Option<Cache> = path
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(|c: &Cache| !c.sites.is_empty());
    if let Some(c) = &cached
        && !print.is_empty()
        && c.fingerprint == print
    {
        return Ok(cached.map_or_default(|c| c.sites));
    }
    let version = ytdlp_version()?;
    if let Some(c) = cached
        && c.version == version
    {
        let sites = c.sites.clone();
        write_cache(path.as_deref(), &Cache { version, fingerprint: print, sites: c.sites });
        return Ok(sites);
    }
    let mut cmd = tools::command(&exe);
    cmd.env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1");
    cmd.args(["--list-extractors", "--ignore-config", "--no-warnings"]);
    let out = tools::run(TOOL, cmd, &CancelToken::new())?;
    let sites = parse_extractors(&String::from_utf8_lossy(&out.stdout));
    if sites.is_empty() {
        return Err(Error::tool(TOOL, "returned no extractors"));
    }
    write_cache(path.as_deref(), &Cache { version, fingerprint: print, sites: sites.clone() });
    Ok(sites)
}

fn write_cache(path: Option<&std::path::Path>, cache: &Cache) {
    let Some(p) = path else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string(cache) {
        let _ = std::fs::write(p, text);
    }
}

/// Case-insensitive substring match on the site name; `query` empty returns everything.
pub fn filter_sites<'a>(sites: &'a [Site], query: &str) -> Vec<&'a Site> {
    let q = norm(query);
    sites.iter().filter(|s| q.is_empty() || norm(&s.name).contains(&q)).collect()
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Host of an http(s) URL, lowercase, without `www.`/port/credentials.
pub fn url_host(url: &str) -> Option<String> {
    let u = url.trim();
    let rest = u.split_once("://").map(|(scheme, r)| (scheme.to_ascii_lowercase(), r))?;
    if rest.0 != "http" && rest.0 != "https" {
        return None;
    }
    let auth = rest.1.split(['/', '?', '#']).next()?;
    let host = auth.rsplit('@').next()?.split(':').next()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    (!host.is_empty() && host.contains('.')).then_some(host)
}

/// Offline check: does the URL's host belong to a known site? Returns that site.
pub fn match_host<'a>(sites: &'a [Site], url: &str) -> Option<&'a Site> {
    let host = url_host(url)?;
    let host_labels: Vec<&str> = host.split('.').collect();
    // Short links and renamed sites whose host label differs from the extractor name.
    let alias = match host.as_str() {
        "youtu.be" => Some("youtube"),
        "x.com" | "t.co" => Some("twitter"),
        "fb.watch" | "fb.com" => Some("facebook"),
        "redd.it" => Some("reddit"),
        "twitch.tv" => Some("twitch"),
        _ => None,
    };
    if let Some(a) = alias
        && let Some(s) = sites.iter().find(|s| norm(&s.id) == a)
    {
        return Some(s);
    }
    // Every dot-suffix joined ("bbc.co.uk" -> "bbccouk", "co.uk" -> "couk", "uk"), plus each single label.
    let mut cands: Vec<String> = Vec::new();
    for i in 0..host_labels.len() {
        cands.push(host_labels[i..].concat());
    }
    cands.extend(host_labels.iter().map(std::string::ToString::to_string));
    sites.iter().find(|s| {
        let k = norm(&s.id);
        k.len() >= 3 && cands.contains(&k)
    })
}

/// Result of [`check_url`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UrlCheck {
    pub supported: bool,
    /// Extractor family that handles it, when known.
    pub site: Option<String>,
    /// `host` (offline match) or `yt-dlp` (asked yt-dlp).
    pub via: &'static str,
    /// Why it is unsupported or what yt-dlp said.
    pub detail: Option<String>,
}

/// Is `url` supported? Matches the host against the extractor list first (fast, offline); otherwise asks yt-dlp
/// to resolve it without downloading.
pub fn check_url(url: &str, cancel: &CancelToken) -> Result<UrlCheck> {
    if url_host(url).is_none() {
        return Err(Error::other("enter a full http:// or https:// link"));
    }
    let sites = supported_sites()?;
    if let Some(s) = match_host(&sites, url) {
        return Ok(UrlCheck { supported: true, site: Some(s.id.clone()), via: "host", detail: None });
    }
    let exe = tool_path(TOOL)?;
    let mut cmd = tools::command(&exe);
    cmd.env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1");
    cmd.args(["--simulate", "--skip-download", "-q", "--no-warnings", "--no-playlist", "--playlist-items", "1"]);
    cmd.args(["--encoding", "utf-8", "--"]).arg(url.trim());
    match tools::run(TOOL, cmd, cancel) {
        Ok(_) => Ok(UrlCheck { supported: true, site: None, via: "yt-dlp", detail: None }),
        Err(Error::Cancelled) => Err(Error::Cancelled),
        Err(Error::Tool { message, .. }) => {
            let m = message.to_ascii_lowercase();
            // The generic extractor is yt-dlp's last resort: if even it fails, no site extractor claims the link.
            let unsupported =
                m.contains("unsupported url") || m.contains("no video could be found") || m.contains("[generic]");
            let detail = message.lines().last().map(|l| l.trim_start_matches("ERROR: ").to_string());
            Ok(UrlCheck { supported: !unsupported, site: None, via: "yt-dlp", detail })
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "10play\n20min (CURRENTLY BROKEN)\nTikTok\ntiktok:user\nvm.tiktok\nyoutube\nYoutube:tab\n\
                        youtube:clip\ngeneric\ngeneric:quoted-html\nTestURL\nbbc.co.uk\nBandcamp\nyoutube:tab\n";

    #[test]
    fn cleans_and_sorts() {
        let s = parse_extractors(LIST);
        let names: Vec<_> = s.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["10play", "Bandcamp", "bbc.co.uk", "TikTok", "vm.tiktok", "youtube"]);
    }

    #[test]
    fn host_matching() {
        let s = parse_extractors(LIST);
        let m = |u: &str| match_host(&s, u).map(|s| s.id.clone());
        assert_eq!(m("https://www.tiktok.com/@a/video/1").as_deref(), Some("TikTok"));
        assert_eq!(m("https://youtu.be/x").as_deref(), Some("youtube"));
        assert_eq!(m("https://music.youtube.com/watch?v=1").as_deref(), Some("youtube"));
        assert_eq!(m("https://www.bbc.co.uk/iplayer").as_deref(), Some("bbc.co.uk"));
        assert_eq!(m("https://artist.bandcamp.com/track/x").as_deref(), Some("Bandcamp"));
        assert_eq!(m("https://example.com/x"), None);
        assert_eq!(m("not a url"), None);
    }

    #[test]
    fn hosts_and_filter() {
        assert_eq!(url_host("https://user@WWW.Example.com:8080/a?b").as_deref(), Some("example.com"));
        assert_eq!(url_host("ftp://a.b/c"), None);
        let s = parse_extractors(LIST);
        assert_eq!(filter_sites(&s, "TIK").len(), 2);
        assert_eq!(filter_sites(&s, "").len(), s.len());
    }
}
