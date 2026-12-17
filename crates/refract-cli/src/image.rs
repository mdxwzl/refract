//! `refract image`: crop, rotate, flip, resize and remove the background.

use anyhow::Result;
use image::DynamicImage;
use refract_core::Error;
use refract_native_media::edit::{self, BgOptions, Rect, ResizeSpec};
use std::path::Path;

use crate::UsageError;
use crate::cli::{ImageArgs, ImageOut, ImageSub};
use crate::ui::{self, human_size};

/// Returns the process exit code.
pub fn run(a: &ImageArgs) -> Result<i32> {
    let r = match &a.sub {
        ImageSub::Crop(x) => crop(x),
        ImageSub::Rotate(x) => rotate(x),
        ImageSub::Flip(x) => flip(x),
        ImageSub::Resize(x) => resize(x),
        ImageSub::RemoveBg(x) => remove_bg(x),
    };
    r.map(|_| 0)
}

fn load(file: &Path) -> Result<DynamicImage> {
    if !file.is_file() {
        return Err(UsageError(format!("{}: no such file", file.display())).into());
    }
    edit::open(file).map_err(|e| anyhow::anyhow!("{}: {e}", file.display()))
}

/// The extension an edited file keeps: the input's when we can write it, else png.
fn same_ext(input: &Path) -> String {
    let ext = input.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "jpeg" | "jpe" => "jpg".into(),
        "png" | "jpg" | "webp" | "gif" | "bmp" | "tiff" | "tif" | "avif" | "qoi" | "tga" => ext,
        _ => "png".into(),
    }
}

/// Save to the requested place. `ext` is the default extension for derived names.
fn finish(img: DynamicImage, input: &Path, suffix: &str, ext: &str, o: &ImageOut, what: &str) -> Result<()> {
    let (w, h) = (img.width(), img.height());
    let dest = if o.in_place {
        input.to_path_buf()
    } else if let Some(p) = &o.out {
        if p.exists() {
            return Err(
                UsageError(format!("{} already exists; choose another name or use --in-place", p.display())).into()
            );
        }
        p.clone()
    } else {
        if let Some(d) = &o.out_dir {
            std::fs::create_dir_all(d)?;
        }
        edit::derived_output(input, suffix, ext, o.out_dir.as_deref())
    };
    // Write next to the destination first so a failed save never damages the original.
    let tmp = dest.with_file_name(format!(
        ".refract-{}.{}",
        std::process::id(),
        dest.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "png".into())
    ));
    let saved = edit::save(img, &tmp);
    if let Err(e) = saved {
        let _ = std::fs::remove_file(&tmp);
        return Err(anyhow::anyhow!("{}: {e}", dest.display()));
    }
    if o.in_place {
        let _ = std::fs::remove_file(&dest);
    }
    std::fs::rename(&tmp, &dest)?;
    let size = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
    eprintln!("{} {what} -> {w}x{h}, {}", ui::green("done"), human_size(size));
    println!("{}", dest.display());
    Ok(())
}

fn crop(a: &crate::cli::ImageCropArgs) -> Result<()> {
    let img = load(&a.file)?;
    let out = if let Some(asp) = &a.aspect {
        let (aw, ah) = edit::parse_aspect(asp).map_err(|e| UsageError(e.to_string()))?;
        edit::crop_aspect(&img, aw, ah)?
    } else {
        let r = Rect::parse(a.rect.as_deref().unwrap_or_default()).map_err(|e| UsageError(e.to_string()))?;
        edit::crop_rect(&img, r).map_err(|e| UsageError(e.to_string()))?
    };
    finish(out, &a.file, "-cropped", &same_ext(&a.file), &a.out, "cropped")
}

fn rotate(a: &crate::cli::ImageRotateArgs) -> Result<()> {
    let img = load(&a.file)?;
    let angle: u16 = a.angle.parse().map_err(|_| UsageError("--angle must be 90, 180 or 270".into()))?;
    finish(edit::rotate(&img, angle)?, &a.file, "-rotated", &same_ext(&a.file), &a.out, "rotated")
}

fn flip(a: &crate::cli::ImageFlipArgs) -> Result<()> {
    let img = load(&a.file)?;
    let horizontal = a.horizontal || !a.vertical;
    finish(edit::flip(&img, horizontal), &a.file, "-flipped", &same_ext(&a.file), &a.out, "flipped")
}

fn parse_fit(s: &str) -> Result<(u32, u32)> {
    let bad = || UsageError(format!("--fit expects WxH like 1920x1080, got '{s}'"));
    let (w, h) = s.split_once(['x', 'X']).ok_or_else(bad)?;
    Ok((w.trim().parse().map_err(|_| bad())?, h.trim().parse().map_err(|_| bad())?))
}

fn resize(a: &crate::cli::ImageResizeArgs) -> Result<()> {
    let spec = if let Some(f) = &a.fit {
        let (w, h) = parse_fit(f)?;
        ResizeSpec::Fit(w, h)
    } else if let Some(p) = a.percent {
        ResizeSpec::Percent(p)
    } else {
        match (a.width, a.height) {
            (Some(w), Some(h)) => ResizeSpec::Exact(w, h),
            (Some(w), None) => ResizeSpec::Width(w),
            (None, Some(h)) => ResizeSpec::Height(h),
            (None, None) => return Err(UsageError("give --width, --height, --percent or --fit".into()).into()),
        }
    };
    let img = load(&a.file)?;
    let out = edit::resize(&img, spec).map_err(|e| UsageError(e.to_string()))?;
    finish(out, &a.file, "-resized", &same_ext(&a.file), &a.out, "resized")
}

fn remove_bg(a: &crate::cli::ImageRemoveBgArgs) -> Result<()> {
    let color = a.color.as_deref().map(edit::parse_color).transpose().map_err(|e| UsageError(e.to_string()))?;
    // Transparency needs an alpha format; a solid fill can stay in the original format.
    let target_ext = |p: &Path| p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let alpha_ok = |e: &str| matches!(e, "png" | "webp");
    if color.is_none() {
        let chosen = if a.out.in_place { Some(target_ext(&a.file)) } else { a.out.out.as_deref().map(target_ext) };
        if let Some(e) = chosen.filter(|e| !alpha_ok(e)) {
            return Err(UsageError(format!(
                "a transparent result needs a .png or .webp output, not .{e} (or give --color)"
            ))
            .into());
        }
    }
    let img = load(&a.file)?;
    let opts = BgOptions { color, feather: a.feather.max(0.0) };
    let started = std::time::Instant::now();
    let out = edit::remove_background(&img, &opts).map_err(|e| match e {
        Error::ToolMissing { hint, .. } => anyhow::anyhow!("the background removal model is not installed. {hint}"),
        e => e.into(),
    })?;
    eprintln!("segmented in {:.1}s", started.elapsed().as_secs_f32());
    let ext = if color.is_some() { same_ext(&a.file) } else { "png".into() };
    let ext = if color.is_none() && a.file.extension().is_some_and(|e| e.eq_ignore_ascii_case("webp")) {
        "webp".into()
    } else {
        ext
    };
    finish(out, &a.file, "-nobg", &ext, &a.out, "background removed")
}
