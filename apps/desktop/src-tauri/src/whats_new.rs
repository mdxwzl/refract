//! What changed in the versions since the last start, from the changelog that is built in.

use serde::Serialize;

const CHANGELOG: &str = include_str!("../../../../CHANGELOG.md");

#[derive(Serialize, Debug, PartialEq)]
pub struct Release {
    version: String,
    date: String,
    groups: Vec<Group>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Group {
    /// `Added`, `Changed`, `Fixed`, `Removed`
    title: String,
    entries: Vec<String>,
}

/// Released versions with entries, newest first.
fn parse(text: &str) -> Vec<Release> {
    let mut releases: Vec<Release> = Vec::new();
    for line in text.lines() {
        if let Some(head) = line.strip_prefix("## [") {
            let (version, date) = head.split_once(']').unwrap_or((head, ""));
            let date = date.trim_start_matches([' ', '-']).to_string();
            releases.push(Release { version: version.into(), date, groups: vec![] });
            continue;
        }
        let Some(release) = releases.last_mut() else { continue };
        if let Some(title) = line.strip_prefix("### ") {
            release.groups.push(Group { title: title.trim().into(), entries: vec![] });
        } else if let Some(group) = release.groups.last_mut() {
            if let Some(entry) = line.strip_prefix("- ") {
                group.entries.push(entry.trim().into());
            } else if let (false, Some(entry)) = (line.trim().is_empty(), group.entries.last_mut()) {
                // the entry goes on in the next line
                entry.push(' ');
                entry.push_str(line.trim());
            }
        }
    }
    releases.retain(|r| numbers(&r.version).is_some() && r.groups.iter().any(|g| !g.entries.is_empty()));
    releases
}

fn numbers(version: &str) -> Option<Vec<u32>> {
    version.split('.').map(|p| p.parse().ok()).collect()
}

/// The releases after version `since` up to this one; without `since` only this one.
#[tauri::command]
pub fn whats_new(since: Option<String>) -> Vec<Release> {
    let now = numbers(env!("CARGO_PKG_VERSION"));
    let since = since.as_deref().and_then(numbers);
    parse(CHANGELOG)
        .into_iter()
        .filter(|r| {
            let v = numbers(&r.version);
            if since.is_some() { v > since && v <= now } else { v == now }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_changelog_format() {
        let text = "# Changelog\n\nIntro\n\n## [Unreleased]\n\n### Added\n- Soon\n\n## [0.5.0] - 2027-01-02\n\n### Added\n\
                    - One that\n  goes on\n- Two\n\n### Fixed\n- Three\n\n## [0.4.9] - 2026-12-31\n\nNo changes.\n";
        let r = parse(text);
        assert_eq!(r.len(), 1, "unreleased and empty versions are left out");
        assert_eq!((r[0].version.as_str(), r[0].date.as_str()), ("0.5.0", "2027-01-02"));
        assert_eq!(r[0].groups[0].entries, ["One that goes on", "Two"]);
        assert_eq!(r[0].groups[1].title, "Fixed");
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(numbers("0.4.10") > numbers("0.4.9"));
        assert_eq!(numbers("Unreleased"), None);
        assert!(!parse(CHANGELOG).is_empty());
    }
}
