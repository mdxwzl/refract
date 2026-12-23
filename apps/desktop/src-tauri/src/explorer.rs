//! "Open in Refract" entries in the Explorer right-click menu (per-user, HKCU). The entry launches the app with the
//! clicked path; the running instance adds the files to the queue and shows its window.
//! macOS needs no switch for this: `Info.plist` lists the file types, and Finder offers Refract under "Open With".
#![cfg_attr(not(windows), allow(dead_code))]

/// The menu label for a UI locale.
pub fn label(locale: &str) -> &'static str {
    if locale.starts_with("de") { "In Refract \u{f6}ffnen" } else { "Open in Refract" }
}

/// Registry key roots (under HKCU\Software\Classes) that get an entry: all files and folders.
const ROOTS: [&str; 2] = ["*\\shell\\OpenInRefract", "Directory\\shell\\OpenInRefract"];
/// Key names used by versions before 0.4 ("Convert with Refract"); removed whenever the entry is (re)installed.
const LEGACY_ROOTS: [&str; 2] = ["*\\shell\\Refract", "Directory\\shell\\Refract"];

/// The `command` default value: the exe followed by the clicked path.
pub fn command_string(exe: &str) -> String {
    format!("\"{exe}\" \"%1\"")
}

#[cfg(windows)]
mod imp {
    use super::*;
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};

    fn classes() -> std::io::Result<RegKey> {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags("Software\\Classes", KEY_READ | winreg::enums::KEY_WRITE)
    }

    fn present(c: &RegKey, roots: &[&str; 2]) -> bool {
        roots.iter().all(|r| c.open_subkey(format!("{r}\\command")).is_ok())
    }

    fn delete(c: &RegKey, roots: &[&str]) -> Result<(), String> {
        for r in roots {
            match c.delete_subkey_all(r) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(())
    }

    /// On when the current or the pre-0.4 entry is installed.
    pub fn enabled() -> bool {
        let Ok(c) = classes() else { return false };
        present(&c, &ROOTS) || present(&c, &LEGACY_ROOTS)
    }

    pub fn set(enabled: bool) -> Result<(), String> {
        let c = classes().map_err(|e| e.to_string())?;
        delete(&c, &LEGACY_ROOTS)?;
        if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let exe = exe.to_string_lossy().into_owned();
            for r in ROOTS {
                let (k, _) = c.create_subkey(r).map_err(|e| e.to_string())?;
                k.set_value("MUIVerb", &label(&crate::tray::current_locale())).map_err(|e| e.to_string())?;
                k.set_value("Icon", &exe).map_err(|e| e.to_string())?;
                let (cmd, _) = c.create_subkey(format!("{r}\\command")).map_err(|e| e.to_string())?;
                cmd.set_value("", &command_string(&exe)).map_err(|e| e.to_string())?;
            }
        } else {
            delete(&c, &ROOTS)?;
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn enabled() -> bool {
        false
    }
    pub fn set(_enabled: bool) -> Result<(), String> {
        Err("The Explorer menu is only available on Windows".into())
    }
}

/// Re-registers the entry (new label after a language change, migration from the old key name) when it is on.
pub fn refresh() {
    if imp::enabled() {
        let _ = imp::set(true);
    }
}

#[tauri::command]
pub fn explorer_menu_enabled() -> bool {
    imp::enabled()
}

#[tauri::command]
pub fn set_explorer_menu(enabled: bool) -> Result<(), String> {
    imp::set(enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_follow_locale() {
        assert_eq!(label("en"), "Open in Refract");
        assert_eq!(label("de"), "In Refract \u{f6}ffnen");
        assert_eq!(label("de-DE"), "In Refract \u{f6}ffnen");
        assert_eq!(label("fr"), "Open in Refract");
    }

    #[test]
    fn new_keys_differ_from_legacy() {
        for (n, l) in ROOTS.iter().zip(LEGACY_ROOTS.iter()) {
            assert_ne!(n, l);
            assert!(n.ends_with("OpenInRefract") && l.ends_with("\\Refract"));
        }
    }

    #[test]
    fn command_quotes_exe_and_arg() {
        assert_eq!(
            command_string(r"C:\Program Files\Refract\refract.exe"),
            r#""C:\Program Files\Refract\refract.exe" "%1""#
        );
    }
}
