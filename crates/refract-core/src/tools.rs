//! Discovery of external command-line tools.
//!
//! Lookup order for a tool:
//! 1. env var `REFRACT_<NAME>` (e.g. `REFRACT_FFMPEG=C:\ffmpeg\bin\ffmpeg.exe`)
//! 2. refract's managed tools dir (`<data dir>/tools/<name>/…`)
//! 3. a sidecar next to the running executable (bundled with the GUI)
//! 4. `PATH`
//! 5. well-known install locations (Program Files, Homebrew, …)
//!
//! Results are cached for the life of the process; call [`clear_cache`] after
//! installing something.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

/// A known external tool.
#[derive(Debug, Clone, Copy)]
pub struct ToolInfo {
    /// Key used in env vars / managed dir, e.g. `"ffmpeg"`.
    pub key: &'static str,
    /// Display name.
    pub name: &'static str,
    /// Executable names to search for (without `.exe`).
    pub exe_names: &'static [&'static str],
    /// Well-known absolute locations (Windows / macOS / Linux). `%VAR%` is expanded.
    pub known_paths: &'static [&'static str],
    pub homepage: &'static str,
    /// winget package id, used by `refract tools install` on Windows.
    pub winget_id: Option<&'static str>,
    /// One-line description of what it unlocks.
    pub unlocks: &'static str,
}

pub const TOOLS: &[ToolInfo] = &[
    ToolInfo {
        key: "ffmpeg",
        name: "FFmpeg",
        exe_names: &["ffmpeg"],
        known_paths: &[
            "%LOCALAPPDATA%\\Microsoft\\WinGet\\Links\\ffmpeg.exe",
            "C:\\ffmpeg\\bin\\ffmpeg.exe",
            "%ProgramFiles%\\ffmpeg\\bin\\ffmpeg.exe",
            "/opt/homebrew/bin/ffmpeg",
            "/usr/local/bin/ffmpeg",
            "/usr/bin/ffmpeg",
        ],
        homepage: "https://ffmpeg.org/download.html",
        winget_id: Some("Gyan.FFmpeg"),
        unlocks: "audio & video conversion",
    },
    ToolInfo {
        key: "ffprobe",
        name: "FFprobe",
        exe_names: &["ffprobe"],
        known_paths: &[
            "%LOCALAPPDATA%\\Microsoft\\WinGet\\Links\\ffprobe.exe",
            "C:\\ffmpeg\\bin\\ffprobe.exe",
            "/opt/homebrew/bin/ffprobe",
            "/usr/local/bin/ffprobe",
            "/usr/bin/ffprobe",
        ],
        homepage: "https://ffmpeg.org/download.html",
        winget_id: Some("Gyan.FFmpeg"),
        unlocks: "media inspection (duration, streams)",
    },
    ToolInfo {
        key: "yt-dlp",
        name: "yt-dlp",
        exe_names: &["yt-dlp"],
        known_paths: &[
            "%LOCALAPPDATA%\\Microsoft\\WinGet\\Links\\yt-dlp.exe",
            "/opt/homebrew/bin/yt-dlp",
            "/usr/local/bin/yt-dlp",
            "/usr/bin/yt-dlp",
        ],
        homepage: "https://github.com/yt-dlp/yt-dlp",
        winget_id: Some("yt-dlp.yt-dlp"),
        unlocks: "Download video or audio from YouTube and other sites",
    },
    ToolInfo {
        key: "soffice",
        name: "LibreOffice",
        exe_names: &["soffice", "libreoffice"],
        known_paths: &[
            "%ProgramFiles%\\LibreOffice\\program\\soffice.exe",
            "%ProgramFiles(x86)%\\LibreOffice\\program\\soffice.exe",
            "/Applications/LibreOffice.app/Contents/MacOS/soffice",
            "/usr/bin/soffice",
            "/usr/lib/libreoffice/program/soffice",
            "/snap/bin/libreoffice",
        ],
        homepage: "https://www.libreoffice.org/download/",
        winget_id: Some("TheDocumentFoundation.LibreOffice"),
        unlocks: "Word, Excel, PowerPoint, OpenDocument, RTF, Visio, Apple iWork",
    },
    ToolInfo {
        key: "pandoc",
        name: "Pandoc",
        exe_names: &["pandoc"],
        known_paths: &[
            "%LOCALAPPDATA%\\Pandoc\\pandoc.exe",
            "%ProgramFiles%\\Pandoc\\pandoc.exe",
            "/opt/homebrew/bin/pandoc",
            "/usr/local/bin/pandoc",
            "/usr/bin/pandoc",
        ],
        homepage: "https://pandoc.org/installing.html",
        winget_id: Some("JohnMacFarlane.Pandoc"),
        unlocks: "Markdown, LaTeX, reStructuredText, Org, AsciiDoc, DocBook, wikis",
    },
    ToolInfo {
        key: "ebook-convert",
        name: "Calibre",
        exe_names: &["ebook-convert"],
        known_paths: &[
            "%ProgramFiles%\\Calibre2\\ebook-convert.exe",
            "%ProgramFiles(x86)%\\Calibre2\\ebook-convert.exe",
            "/Applications/calibre.app/Contents/MacOS/ebook-convert",
            "/usr/bin/ebook-convert",
        ],
        homepage: "https://calibre-ebook.com/download",
        winget_id: Some("calibre.calibre"),
        unlocks: "EPUB, MOBI, AZW3, FB2, LIT and other ebooks",
    },
    ToolInfo {
        key: "gs",
        name: "Ghostscript",
        exe_names: &["gswin64c", "gswin32c", "gs"],
        known_paths: &["/opt/homebrew/bin/gs", "/usr/local/bin/gs", "/usr/bin/gs"],
        homepage: "https://ghostscript.com/releases/gsdnld.html",
        winget_id: None, // not on winget; refract-external installs it from Artifex's GitHub releases
        unlocks: "PostScript, EPS, PDF/A, PDF compression",
    },
    ToolInfo {
        key: "gifsicle",
        name: "Gifsicle",
        exe_names: &["gifsicle"],
        known_paths: &["/opt/homebrew/bin/gifsicle", "/usr/local/bin/gifsicle", "/usr/bin/gifsicle"],
        homepage: "https://www.lcdf.org/gifsicle/",
        winget_id: None, // not on winget; refract-external installs the official Windows build
        unlocks: "much smaller GIFs (lossy compression, optimisation)",
    },
    ToolInfo {
        key: "whisper",
        name: "Whisper (whisper.cpp)",
        exe_names: &["whisper-cli"],
        known_paths: &[],
        homepage: "https://github.com/ggml-org/whisper.cpp",
        winget_id: None, // refract-external installs the official Windows build plus the base model
        unlocks: "Subtitles and transcripts from speech, offline",
    },
    ToolInfo {
        key: "bg-model",
        name: "Background removal model",
        exe_names: &["u2netp.onnx"], // a model file, not an executable
        known_paths: &[],
        homepage: "https://github.com/danielgatis/rembg/releases/tag/v0.0.0",
        winget_id: None, // refract-external downloads the u2netp model (4.7 MB) into the tools folder
        unlocks: "removing image backgrounds, offline",
    },
    ToolInfo {
        key: "inkscape",
        name: "Inkscape",
        exe_names: &["inkscape"],
        known_paths: &[
            "%ProgramFiles%\\Inkscape\\bin\\inkscape.exe",
            "/Applications/Inkscape.app/Contents/MacOS/inkscape",
            "/usr/bin/inkscape",
        ],
        homepage: "https://inkscape.org/release/",
        winget_id: Some("Inkscape.Inkscape"),
        unlocks: "Illustrator, EMF/WMF, CorelDRAW, vector ↔ vector",
    },
    ToolInfo {
        key: "magick",
        name: "ImageMagick",
        exe_names: &["magick"],
        known_paths: &["/opt/homebrew/bin/magick", "/usr/local/bin/magick", "/usr/bin/magick"],
        homepage: "https://imagemagick.org/script/download.php",
        winget_id: Some("ImageMagick.ImageMagick"),
        unlocks: "rare image formats (XCF, PCX, JPEG 2000, SGI …)",
    },
    ToolInfo {
        key: "7z",
        name: "7-Zip",
        exe_names: &["7z", "7zz", "7za"],
        known_paths: &[
            "%ProgramFiles%\\7-Zip\\7z.exe",
            "%ProgramFiles(x86)%\\7-Zip\\7z.exe",
            "/opt/homebrew/bin/7zz",
            "/usr/bin/7z",
        ],
        homepage: "https://www.7-zip.org/download.html",
        winget_id: Some("7zip.7zip"),
        unlocks: "RAR, CAB, ISO and other archives",
    },
    ToolInfo {
        key: "tesseract",
        name: "Tesseract OCR",
        exe_names: &["tesseract"],
        known_paths: &[
            "%ProgramFiles%\\Tesseract-OCR\\tesseract.exe",
            "/opt/homebrew/bin/tesseract",
            "/usr/bin/tesseract",
        ],
        homepage: "https://github.com/tesseract-ocr/tesseract",
        winget_id: Some("UB-Mannheim.TesseractOCR"),
        unlocks: "OCR: images & scanned PDFs → text",
    },
];

pub fn info(key: &str) -> Option<&'static ToolInfo> {
    TOOLS.iter().find(|t| t.key == key)
}

fn cache() -> &'static Mutex<HashMap<&'static str, Option<PathBuf>>> {
    static C: OnceLock<Mutex<HashMap<&'static str, Option<PathBuf>>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

pub fn clear_cache() {
    cache().lock().unwrap().clear();
}

/// refract's data directory (`%APPDATA%\refract` on Windows).
pub fn data_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("dev", "refract", "refract").map(|d| d.data_dir().to_path_buf())
}

/// Directory where `refract tools install` puts managed tools.
pub fn managed_dir() -> Option<PathBuf> {
    data_dir().map(|d| d.join("tools"))
}

/// Find the executable for a known tool key (see [`TOOLS`]).
pub fn find(key: &str) -> Option<PathBuf> {
    let info = info(key)?;
    if let Some(hit) = cache().lock().unwrap().get(info.key) {
        return hit.clone();
    }
    let found = locate(info);
    tracing::debug!("tool {}: {:?}", info.key, found);
    cache().lock().unwrap().insert(info.key, found.clone());
    found
}

fn exe(name: &str) -> String {
    if name.ends_with(".onnx") {
        return name.to_string();
    }
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

fn locate(info: &ToolInfo) -> Option<PathBuf> {
    // 1. env override
    let env_key = format!("REFRACT_{}", info.key.to_ascii_uppercase().replace('-', "_"));
    if let Ok(p) = std::env::var(&env_key) {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    // 2. managed dir: search recursively (depth 4) for the exe
    if let Some(dir) = managed_dir().map(|d| d.join(info.key)) {
        for name in info.exe_names {
            if let Some(p) = find_in_tree(&dir, &exe(name), 4) {
                return Some(p);
            }
        }
        // Older whisper.cpp builds call the CLI `main`; only trust that name inside our own install dir.
        if info.key == "whisper"
            && let Some(p) = find_in_tree(&dir, &exe("main"), 4)
        {
            return Some(p);
        }
    }
    // 3. sidecar next to current exe (Tauri bundles sidecars as `<name>-<triple>.exe` or `<name>.exe`)
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        for name in info.exe_names {
            let p = dir.join(exe(name));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    // 4. PATH
    for name in info.exe_names {
        if let Ok(p) = which::which(name) {
            return Some(p);
        }
    }
    // 5. known locations
    for raw in info.known_paths {
        let p = PathBuf::from(expand_env(raw));
        if p.is_file() {
            return Some(p);
        }
    }
    // Windows: also glob Ghostscript's versioned dir.
    #[cfg(windows)]
    if info.key == "gs" {
        for root in ["C:\\Program Files\\gs", "C:\\Program Files (x86)\\gs"] {
            if let Some(p) = find_in_tree(Path::new(root), "gswin64c.exe", 3) {
                return Some(p);
            }
        }
    }
    // Windows: winget portable packages live in `Packages\yt-dlp.yt-dlp_<source>` when no link was created.
    #[cfg(windows)]
    if info.key == "yt-dlp" {
        let root = PathBuf::from(expand_env("%LOCALAPPDATA%\\Microsoft\\WinGet\\Packages"));
        if let Ok(rd) = std::fs::read_dir(&root) {
            let mut dirs: Vec<PathBuf> = rd
                .filter_map(std::result::Result::ok)
                .filter(|e| e.file_name().to_string_lossy().starts_with("yt-dlp.yt-dlp"))
                .map(|e| e.path())
                .collect();
            dirs.sort();
            for d in dirs.into_iter().rev() {
                if let Some(p) = find_in_tree(&d, "yt-dlp.exe", 1) {
                    return Some(p);
                }
            }
        }
    }
    // Windows: tools installed into versioned dirs, e.g. "ImageMagick-7.1.2-Q16-HDRI".
    #[cfg(windows)]
    for (key, prefix, exe_name) in
        [("magick", "ImageMagick-", "magick.exe"), ("inkscape", "Inkscape", "bin\\inkscape.exe")]
    {
        if info.key != key {
            continue;
        }
        for root in ["C:\\Program Files", "C:\\Program Files (x86)"] {
            let Ok(rd) = std::fs::read_dir(root) else { continue };
            let mut dirs: Vec<PathBuf> = rd
                .filter_map(std::result::Result::ok)
                .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
                .map(|e| e.path().join(exe_name))
                .filter(|p| p.is_file())
                .collect();
            dirs.sort();
            if let Some(p) = dirs.pop() {
                return Some(p);
            }
        }
    }
    None
}

fn find_in_tree(dir: &Path, file: &str, depth: usize) -> Option<PathBuf> {
    let candidate = dir.join(file);
    if candidate.is_file() {
        return Some(candidate);
    }
    if depth == 0 {
        return None;
    }
    let mut subdirs: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(std::result::Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    subdirs.sort();
    subdirs.into_iter().rev().find_map(|d| find_in_tree(&d, file, depth - 1))
}

fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var = &after[..end];
            match std::env::var(var) {
                Ok(v) => out.push_str(&v),
                Err(_) => return String::new(), // unresolvable → path won't exist
            }
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

/// Build a `Command` for a tool that never opens a console window on Windows.
pub fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// First line of `<tool> --version` (or `-version` for ffmpeg).
pub fn version(key: &str) -> Option<String> {
    let path = find(key)?;
    if key == "whisper" || key == "bg-model" {
        return None; // whisper-cli has no --version flag; the model is a data file
    }
    if key == "soffice" {
        // `soffice --version` on Windows is a GUI binary that allocates its own console window and waits for
        // Enter, so read the version from `program/bootstrap.ini` instead of running it.
        let ini = std::fs::read_to_string(path.with_file_name("bootstrap.ini")).ok();
        if let Some(v) = ini.as_deref().and_then(|s| s.lines().find_map(|l| l.strip_prefix("ProductKey="))) {
            return Some(v.trim().to_string());
        }
        if cfg!(windows) {
            return None;
        }
    }
    if key == "7z" {
        // 7-Zip has no version flag; its banner ("7-Zip 24.09 (x64) : Copyright ...") is printed without arguments.
        let out = command(&path).output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout).to_string();
        let line = s.lines().find(|l| l.trim_start().starts_with("7-Zip"))?;
        return Some(line.split(" : ").next().unwrap_or(line).trim().to_string());
    }
    let flag = if key == "ffmpeg" || key == "ffprobe" { "-version" } else { "--version" };
    let out = command(&path).arg(flag).output().ok()?;
    let s = String::from_utf8_lossy(if out.stdout.is_empty() { &out.stderr } else { &out.stdout }).to_string();
    s.lines().find(|l| !l.trim().is_empty()).map(|l| l.trim().to_string())
}

/// Install hint for an [`Availability::Missing`](crate::Availability).
pub fn install_hint(key: &str) -> String {
    match info(key) {
        Some(t) if t.key == "bg-model" => {
            "Install it with `refract tools install bg-model` or from the Edit image view (downloads a 4.7 MB model)"
                .to_string()
        }
        Some(t) if t.key == "whisper" && cfg!(windows) => {
            "Install it with `refract tools install whisper` or from Settings (downloads whisper.cpp and a model)"
                .to_string()
        }
        Some(t) => match t.winget_id {
            Some(id) if cfg!(windows) => {
                format!("Install it with `refract tools install {}` (winget {id}) or from {}", t.key, t.homepage)
            }
            _ => format!("Install {} from {}", t.name, t.homepage),
        },
        None => format!("Install {key}"),
    }
}

/// Run a prepared command to completion, polling for cancellation. On
/// failure returns an [`Error::Tool`](crate::Error) carrying the last lines of stderr.
pub fn run(tool: &str, mut cmd: Command, cancel: &crate::backend::CancelToken) -> crate::Result<std::process::Output> {
    use std::process::Stdio;
    use std::time::Duration;
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| crate::Error::tool(tool, format!("could not start: {e}")))?;

    // Drain pipes on threads so the child never blocks on a full pipe.
    let mut so = child.stdout.take().unwrap();
    let mut se = child.stderr.take().unwrap();
    let t_out = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = std::io::Read::read_to_end(&mut so, &mut v);
        v
    });
    let t_err = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = std::io::Read::read_to_end(&mut se, &mut v);
        v
    });

    let status = loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(crate::Error::Cancelled);
        }
        match child.try_wait()? {
            Some(s) => break s,
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    let stdout = t_out.join().unwrap_or_default();
    let stderr = t_err.join().unwrap_or_default();
    if !status.success() {
        let text = String::from_utf8_lossy(&stderr);
        let tail: Vec<&str> = text.lines().rev().filter(|l| !l.trim().is_empty()).take(6).collect();
        let msg = tail.into_iter().rev().collect::<Vec<_>>().join("\n");
        return Err(crate::Error::tool(tool, if msg.is_empty() { format!("exited with {status}") } else { msg }));
    }
    Ok(std::process::Output { status, stdout, stderr })
}
