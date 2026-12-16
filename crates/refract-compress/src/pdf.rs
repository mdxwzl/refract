//! PDF compression with Ghostscript's `pdfwrite`: a preset (image resolution and quality) plus an
//! optional image DPI override; fit-to-size tries stronger settings until the file is small enough.

use refract_core::{Ctx, Error, Options, Result, tools};
use std::ffi::OsString;
use std::path::Path;

pub const PRESETS: &[&str] = &["prepress", "printer", "ebook", "screen"];

/// Preset for a slider level: light keeps print quality, strong shrinks images to screen resolution.
pub fn preset_for(level: u8) -> &'static str {
    match level {
        0..=19 => "prepress",
        20..=44 => "printer",
        45..=74 => "ebook",
        _ => "screen",
    }
}

/// Image resolution a preset downsamples to.
fn preset_dpi(preset: &str) -> i64 {
    match preset {
        "prepress" | "printer" => 300,
        "ebook" => 150,
        _ => 72,
    }
}

pub fn describe(o: &Options) -> String {
    let preset = preset_name(o);
    let dpi = o.i64_or("dpi", 0);
    let mut s = format!("{preset}, images at {} dpi", if dpi > 0 { dpi } else { preset_dpi(preset) });
    if o.bool_or("grayscale", false) {
        s.push_str(", grayscale");
    }
    s
}

fn preset_name(o: &Options) -> &'static str {
    let p = o.str("preset").unwrap_or("ebook");
    PRESETS.iter().copied().find(|x| *x == p).unwrap_or("ebook")
}

/// Ghostscript command line (without the program).
pub(crate) fn build_args(input: &Path, output: &Path, preset: &str, dpi: i64, grayscale: bool) -> Vec<OsString> {
    let mut a: Vec<OsString> =
        ["-dBATCH", "-dNOPAUSE", "-dSAFER", "-dQUIET", "-sDEVICE=pdfwrite"].iter().map(Into::into).collect();
    a.push("-dCompatibilityLevel=1.6".into());
    a.push(format!("-dPDFSETTINGS=/{preset}").into());
    // Keep pages as they are (the presets would otherwise auto-rotate by text direction).
    a.push("-dAutoRotatePages=/None".into());
    if dpi > 0 {
        let d = dpi.clamp(36, 600);
        for k in ["Color", "Gray", "Mono"] {
            a.push(format!("-dDownsample{k}Images=true").into());
            a.push(format!("-d{k}ImageResolution={d}").into());
            a.push(format!("-d{k}ImageDownsampleThreshold=1.0").into());
        }
    }
    if grayscale {
        a.push("-sColorConversionStrategy=Gray".into());
        a.push("-dProcessColorModel=/DeviceGray".into());
    }
    let mut o = OsString::from("-sOutputFile=");
    o.push(output);
    a.push(o);
    a.push(input.as_os_str().to_owned());
    a
}

fn run_gs(input: &Path, output: &Path, preset: &str, dpi: i64, gray: bool, ctx: &Ctx) -> Result<()> {
    let gs = tools::find("gs").ok_or_else(|| {
        Error::tool("Ghostscript", format!("Ghostscript is needed to compress PDFs. {}", tools::install_hint("gs")))
    })?;
    ctx.check_cancel()?;
    let mut cmd = tools::command(&gs);
    cmd.args(build_args(input, output, preset, dpi, gray));
    tools::run("Ghostscript", cmd, ctx.cancel_token())?;
    Ok(())
}

/// Never hand back something bigger than the input.
fn keep_smaller(input: &Path, output: &Path) -> Result<Option<String>> {
    if crate::file_len(output)? >= crate::file_len(input)? {
        std::fs::copy(input, output)?;
        return Ok(Some("Could not make this PDF smaller; the original was kept".into()));
    }
    Ok(None)
}

pub fn compress(input: &Path, output: &Path, o: &Options, ctx: &Ctx) -> Result<Option<String>> {
    run_gs(input, output, preset_name(o), o.i64_or("dpi", 0), o.bool_or("grayscale", false), ctx)?;
    ctx.progress(0.95);
    keep_smaller(input, output)
}

/// Light to strong.
const LADDER: &[(&str, i64)] =
    &[("printer", 0), ("ebook", 0), ("ebook", 110), ("screen", 0), ("screen", 60), ("screen", 45), ("screen", 36)];

pub fn compress_fit(input: &Path, output: &Path, o: &Options, target: u64, ctx: &Ctx) -> Result<Option<String>> {
    let gray = o.bool_or("grayscale", false);
    let size = crate::file_len(input)?;
    let try_step = |i: usize| -> Result<(std::path::PathBuf, u64)> {
        let out = ctx.scratch.join(format!("pdf-step-{i}.pdf"));
        run_gs(input, &out, LADDER[i].0, LADDER[i].1, gray, ctx)?;
        let len = crate::file_len(&out)?;
        Ok((out, len))
    };
    // Already within the target: a light pass is enough (and the original is kept if it does not help).
    let (mut lo, mut hi) = (0usize, LADDER.len() - 1);
    if size <= target {
        hi = 0;
    }
    let (last, last_len) = try_step(hi)?;
    ctx.progress(0.3);
    if size > target && last_len > target {
        // Even the strongest step does not fit: deliver it as the smallest possible result.
        std::fs::copy(&last, output)?;
        let mb = target as f64 / 1e6;
        return Ok(Some(if keep_smaller(input, output)?.is_some() {
            format!("Could not reach {mb:.2} MB; the original was kept")
        } else {
            format!("Could not reach {mb:.2} MB; the smallest result is {:.2} MB", last_len as f64 / 1e6)
        }));
    }
    let mut best = (last_len <= target).then_some(last);
    // Binary search for the lightest step that fits.
    let mut runs = 1.0f32;
    while lo < hi {
        let mid = (lo + hi) / 2;
        let (p, len) = try_step(mid)?;
        runs += 1.0;
        ctx.progress(0.3 + 0.6 * runs / 5.0);
        if len <= target {
            best = Some(p);
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    let best = best.ok_or_else(|| Error::other("PDF compression produced no output"))?;
    std::fs::copy(&best, output)?;
    keep_smaller(input, output)?;
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::effective;

    fn args(o: &Options) -> Vec<String> {
        build_args(
            Path::new("in.pdf"),
            Path::new("o.pdf"),
            preset_name(o),
            o.i64_or("dpi", 0),
            o.bool_or("grayscale", false),
        )
        .into_iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect()
    }

    #[test]
    fn levels_pick_presets() {
        assert_eq!(preset_for(0), "prepress");
        assert_eq!(preset_for(30), "printer");
        assert_eq!(preset_for(50), "ebook");
        assert_eq!(preset_for(100), "screen");
        let a = args(&effective("pdf", 100, &Options::new()));
        assert!(a.contains(&"-dPDFSETTINGS=/screen".to_string()));
        assert!(a.contains(&"-sDEVICE=pdfwrite".to_string()) && a.contains(&"-dCompatibilityLevel=1.6".to_string()));
        assert!(!a.iter().any(|x| x.contains("ImageResolution")));
        assert_eq!(a.last().unwrap(), "in.pdf");
    }

    #[test]
    fn dpi_override_and_grayscale() {
        let a = args(&effective("pdf", 50, &Options::new().with("dpi", "100").with("grayscale", "true")));
        assert!(a.contains(&"-dPDFSETTINGS=/ebook".to_string()));
        assert!(a.contains(&"-dColorImageResolution=100".to_string()));
        assert!(a.contains(&"-dGrayImageResolution=100".to_string()));
        assert!(a.contains(&"-sColorConversionStrategy=Gray".to_string()));
    }

    #[test]
    fn describe_text() {
        assert_eq!(describe(&effective("pdf", 50, &Options::new())), "ebook, images at 150 dpi");
        assert_eq!(describe(&effective("pdf", 50, &Options::new().with("dpi", "96"))), "ebook, images at 96 dpi");
    }
}
