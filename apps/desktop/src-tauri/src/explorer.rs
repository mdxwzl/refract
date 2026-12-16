//! "Convert with Refract" entries in the Explorer right-click menu (per-user, HKCU).

const LABEL: &str = "Convert with Refract";
/// Registry key roots (under HKCU\Software\Classes) that get an entry: all files and folders.
const ROOTS: [&str; 2] = ["*\\shell\\Refract", "Directory\\shell\\Refract"];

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

    pub fn enabled() -> bool {
        let Ok(c) = classes() else { return false };
        ROOTS.iter().all(|r| c.open_subkey(format!("{r}\\command")).is_ok())
    }

    pub fn set(enabled: bool) -> Result<(), String> {
        let c = classes().map_err(|e| e.to_string())?;
        if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let exe = exe.to_string_lossy().into_owned();
            for r in ROOTS {
                let (k, _) = c.create_subkey(r).map_err(|e| e.to_string())?;
                k.set_value("MUIVerb", &LABEL).map_err(|e| e.to_string())?;
                k.set_value("Icon", &exe).map_err(|e| e.to_string())?;
                let (cmd, _) = c.create_subkey(format!("{r}\\command")).map_err(|e| e.to_string())?;
                cmd.set_value("", &command_string(&exe)).map_err(|e| e.to_string())?;
            }
        } else {
            for r in ROOTS {
                match c.delete_subkey_all(r) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.to_string()),
                }
            }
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
    fn command_quotes_exe_and_arg() {
        assert_eq!(
            command_string(r"C:\Program Files\Refract\refract.exe"),
            r#""C:\Program Files\Refract\refract.exe" "%1""#
        );
    }
}
