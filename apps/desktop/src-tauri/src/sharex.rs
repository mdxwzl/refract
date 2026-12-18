//! Optional `ShareX` integration: upload finished files by handing them to `ShareX.exe`.

use std::path::{Path, PathBuf};

/// Where ShareX.exe may live, in lookup order. Pure so it can be tested.
fn candidates(
    program_files: Option<&str>,
    program_files_x86: Option<&str>,
    steam: Option<&str>,
    path_var: Option<&str>,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for pf in [program_files, program_files_x86].into_iter().flatten() {
        out.push(Path::new(pf).join("ShareX").join("ShareX.exe"));
    }
    if let Some(s) = steam {
        out.push(Path::new(s).join("steamapps").join("common").join("ShareX").join("ShareX.exe"));
    }
    if let Some(p) = path_var {
        for dir in std::env::split_paths(p) {
            out.push(dir.join("ShareX.exe"));
        }
    }
    out
}

#[cfg(windows)]
fn steam_path() -> Option<String> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags("Software\\Valve\\Steam", KEY_READ)
        .ok()?
        .get_value::<String, _>("SteamPath")
        .ok()
}

#[cfg(not(windows))]
fn steam_path() -> Option<String> {
    None
}

fn find() -> Option<PathBuf> {
    let var = |k: &str| std::env::var(k).ok();
    candidates(
        var("ProgramFiles").as_deref(),
        var("ProgramFiles(x86)").as_deref(),
        steam_path().as_deref(),
        var("PATH").as_deref(),
    )
    .into_iter()
    .find(|p| p.is_file())
}

#[tauri::command]
pub async fn sharex_available() -> bool {
    find().is_some()
}

/// Starts `ShareX` once per file (it uploads with the user's after-upload settings); does not wait for it.
#[tauri::command]
pub fn sharex_upload(paths: Vec<String>) -> Result<(), String> {
    let exe = find().ok_or("ShareX was not found")?;
    for p in paths.iter().filter(|p| Path::new(p).is_file()) {
        refract_core::tools::command(&exe).arg(p).spawn().map_err(|e| format!("Could not start ShareX: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_order() {
        let c = candidates(Some("C:\\PF"), Some("C:\\PF86"), Some("D:\\Steam"), None);
        assert_eq!(c.len(), 3);
        assert!(c[0].starts_with("C:\\PF") && c[0].ends_with("ShareX.exe"));
        assert!(c[1].to_string_lossy().contains("PF86"));
        assert!(c[2].to_string_lossy().contains("steamapps"));
    }

    #[test]
    fn path_entries_and_missing() {
        let joined = std::env::join_paths(["/a", "/b"]).unwrap();
        let c = candidates(None, None, None, joined.to_str());
        assert_eq!(c.len(), 2);
        assert!(c[1].ends_with("ShareX.exe"));
        assert!(candidates(None, None, None, None).is_empty());
    }
}
