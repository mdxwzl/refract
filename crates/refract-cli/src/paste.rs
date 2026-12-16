//! `refract paste`: save (and optionally convert) the image on the clipboard.

use anyhow::{Context, Result, anyhow};
use std::path::{Path, PathBuf};

use crate::UsageError;
use crate::cli::{ConvertArgs, PasteArgs};
use refract_core::{CancelToken, Engine};

/// The clipboard image as PNG bytes.
fn clipboard_png() -> Result<Vec<u8>> {
    let mut cb = arboard::Clipboard::new().map_err(|e| anyhow!("could not open the clipboard: {e}"))?;
    let img = cb.get_image().map_err(|_| anyhow!("the clipboard has no image (copy or screenshot one first)"))?;
    let (w, h) = (img.width as u32, img.height as u32);
    let buf = image::RgbaImage::from_raw(w, h, img.bytes.into_owned()).context("unexpected clipboard image data")?;
    let mut out = std::io::Cursor::new(Vec::new());
    buf.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// `name.ext`, or `name (1).ext`, ... when it exists already.
fn unique(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    (1..).map(|n| dir.join(format!("{stem} ({n}).{ext}"))).find(|p| !p.exists()).expect("endless range")
}

pub fn run(engine: &Engine, a: &PasteArgs, cancel: &CancelToken) -> Result<i32> {
    let to = a.to.as_deref().map(|t| t.trim_start_matches('.').to_ascii_lowercase());
    let out_dir = match &a.out {
        Some(o) if Path::new(o).is_dir() || o.ends_with(['/', '\\']) => PathBuf::from(o),
        Some(_) => PathBuf::from("."),
        None => PathBuf::from("."),
    };
    if let Some(o) = &a.out
        && !out_dir.is_dir()
    {
        std::fs::create_dir_all(&out_dir).with_context(|| format!("could not create {o}"))?;
    }
    let png = clipboard_png()?;
    if matches!(to.as_deref(), None | Some("png")) {
        let target = match &a.out {
            Some(o)
                if !out_dir.as_os_str().is_empty() && Path::new(o).extension().is_some() && !Path::new(o).is_dir() =>
            {
                PathBuf::from(o)
            }
            _ if a.overwrite => out_dir.join("clipboard.png"),
            _ => unique(&out_dir, "clipboard", "png"),
        };
        std::fs::write(&target, png)?;
        println!("{} {}", crate::ui::green("✓"), target.display());
        return Ok(0);
    }
    let to = to.unwrap_or_default();
    if refract_core::format::get(&to).is_none() {
        return Err(UsageError(format!("unknown format '{to}' (run `refract formats` to list known formats)")).into());
    }
    let tmp = tempfile::tempdir()?;
    let src = tmp.path().join("clipboard.png");
    std::fs::write(&src, png)?;
    let args = ConvertArgs {
        inputs: vec![src.to_string_lossy().into_owned()],
        to: Some(to),
        from: Some("png".into()),
        out: Some(a.out.clone().unwrap_or_else(|| out_dir.to_string_lossy().into_owned())),
        overwrite: a.overwrite,
        ..Default::default()
    };
    Ok(crate::convert::run_convert(engine, &args, cancel)?.exit_code())
}
