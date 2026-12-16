//! File system times (created / modified / accessed).

use std::io;
use std::path::Path;
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, Default)]
pub struct Times {
    pub created: Option<SystemTime>,
    pub modified: Option<SystemTime>,
    pub accessed: Option<SystemTime>,
}

/// Whether the creation time can be changed on this platform.
pub const CAN_SET_CREATED: bool = cfg!(windows);

pub fn get(path: &Path) -> Times {
    match std::fs::metadata(path) {
        Ok(m) => Times { created: m.created().ok(), modified: m.modified().ok(), accessed: m.accessed().ok() },
        Err(_) => Times::default(),
    }
}

/// Set the times that are `Some`; the others stay as they are.
#[cfg(windows)]
pub fn set(path: &Path, t: &Times) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::time::UNIX_EPOCH;
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        FILE_WRITE_ATTRIBUTES, OPEN_EXISTING, SetFileTime,
    };

    fn ft(t: SystemTime) -> FILETIME {
        // 100 ns ticks since 1601-01-01.
        let ticks = match t.duration_since(UNIX_EPOCH) {
            Ok(d) => 116_444_736_000_000_000i128 + (d.as_nanos() / 100) as i128,
            Err(e) => 116_444_736_000_000_000i128 - (e.duration().as_nanos() / 100) as i128,
        }
        .max(0) as u64;
        FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 }
    }

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is a NUL-terminated UTF-16 path; the handle is closed before returning.
    unsafe {
        let h = CreateFileW(
            wide.as_ptr(),
            FILE_WRITE_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        );
        if h == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let (c, a, m) = (t.created.map(ft), t.accessed.map(ft), t.modified.map(ft));
        let p = |v: &Option<FILETIME>| v.as_ref().map_or(std::ptr::null(), |x| x as *const FILETIME);
        let ok = SetFileTime(h, p(&c), p(&a), p(&m));
        let err = io::Error::last_os_error();
        CloseHandle(h);
        if ok == 0 {
            return Err(err);
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn set(path: &Path, t: &Times) -> io::Result<()> {
    use filetime::FileTime;
    if t.created.is_some() {
        return Err(io::Error::new(io::ErrorKind::Unsupported, "the creation time cannot be changed on this system"));
    }
    if t.modified.is_none() && t.accessed.is_none() {
        return Ok(());
    }
    let cur = std::fs::metadata(path)?;
    let a = t.accessed.map(FileTime::from_system_time).unwrap_or_else(|| FileTime::from_last_access_time(&cur));
    let m = t.modified.map(FileTime::from_system_time).unwrap_or_else(|| FileTime::from_last_modification_time(&cur));
    filetime::set_file_times(path, a, m)
}
