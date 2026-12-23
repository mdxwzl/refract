//! Files on the clipboard: what Explorer and Finder put there on "Copy", and the other way round.

/// Files copied in Explorer (`CF_HDROP`) or Finder, as paths. Empty when the clipboard holds none.
#[cfg(windows)]
pub fn read_files() -> Vec<String> {
    clipboard_win::get_clipboard::<Vec<String>, _>(clipboard_win::formats::FileList).unwrap_or_default()
}

#[cfg(target_os = "macos")]
pub fn read_files() -> Vec<String> {
    arboard::Clipboard::new()
        .and_then(|mut c| c.get().file_list())
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn read_files() -> Vec<String> {
    Vec::new()
}

/// Replace the clipboard's content with these files (they exist).
#[cfg(windows)]
pub fn write_files(paths: &[String]) -> Result<(), String> {
    use clipboard_win::{Clipboard, Setter, formats};
    let _clip = Clipboard::new_attempts(10).map_err(|e| format!("Clipboard is busy: {e}"))?;
    clipboard_win::raw::empty().map_err(|e| format!("Could not copy: {e}"))?;
    formats::FileList.write_clipboard(paths).map_err(|e| format!("Could not copy: {e}"))
}

#[cfg(target_os = "macos")]
pub fn write_files(paths: &[String]) -> Result<(), String> {
    arboard::Clipboard::new().and_then(|mut c| c.set().file_list(paths)).map_err(|e| format!("Could not copy: {e}"))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn write_files(_paths: &[String]) -> Result<(), String> {
    Err("Copying files is only supported on Windows and macOS".into())
}
