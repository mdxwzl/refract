//! `refract pdf`: merge, split, extract, delete, rotate, OCR and info.

use anyhow::Result;
use refract_core::{CancelToken, Ctx, Error};
use refract_pdf::{MergeOptions, OcrOptions, PageFit, SplitMode};
use std::path::{Path, PathBuf};

use crate::UsageError;
use crate::cli::{PdfArgs, PdfInfoArgs, PdfMergeArgs, PdfOcrArgs, PdfPagesArgs, PdfRotateArgs, PdfSplitArgs, PdfSub};
use crate::ui::{self, bold, dim, human_size};

/// Returns the process exit code (0 ok, 1 failed, 130 cancelled).
pub fn run(a: &PdfArgs, cancel: &CancelToken) -> Result<i32> {
    let r = match &a.sub {
        PdfSub::Merge(x) => merge(x, cancel),
        PdfSub::Split(x) => split(x, cancel),
        PdfSub::Extract(x) => pages(x, true),
        PdfSub::Delete(x) => pages(x, false),
        PdfSub::Rotate(x) => rotate(x),
        PdfSub::Ocr(x) => ocr(x, cancel),
        PdfSub::Info(x) => return info(x),
    };
    match r {
        Err(e) if matches!(e.downcast_ref::<Error>(), Some(Error::Cancelled)) => Ok(130),
        r => r.map(|_| 0),
    }
}

/// Run `f` with a scratch dir and a context that draws a one-line progress counter on a terminal.
fn with_ctx<T>(cancel: &CancelToken, f: impl FnOnce(&Ctx) -> refract_core::Result<T>) -> Result<T> {
    let scratch = std::env::temp_dir().join(format!("refract-pdf-{}", std::process::id()));
    std::fs::create_dir_all(&scratch)?;
    let tty = console::Term::stderr().is_term();
    let progress = move |p: f32| {
        if tty {
            eprint!("\r{:>3}%", (p * 100.0).round() as u32);
        }
    };
    let ctx = Ctx::new(&progress, cancel, &scratch);
    let r = f(&ctx);
    if tty {
        eprint!("\r    \r");
    }
    let _ = std::fs::remove_dir_all(&scratch);
    Ok(r?)
}

fn check_input(p: &Path) -> Result<()> {
    if !p.is_file() {
        return Err(UsageError(format!("{}: no such file", p.display())).into());
    }
    Ok(())
}

fn page_total(file: &Path) -> Result<u32> {
    check_input(file)?;
    Ok(refract_pdf::page_count(file)?)
}

fn target(out: &Option<PathBuf>, input: &Path, suffix: &str) -> Result<PathBuf> {
    match out {
        Some(p) if p.exists() => {
            Err(UsageError(format!("{} already exists; choose another name or remove it", p.display())).into())
        }
        Some(p) => Ok(p.clone()),
        None => Ok(refract_pdf::derived_output(input, suffix, None)),
    }
}

fn merge(a: &PdfMergeArgs, cancel: &CancelToken) -> Result<()> {
    for f in &a.files {
        check_input(f)?;
    }
    let out = match &a.out {
        Some(p) if p.exists() => {
            return Err(UsageError(format!("{} already exists; choose another name or remove it", p.display())).into());
        }
        Some(p) => p.clone(),
        None => {
            let first = &a.files[0];
            let dir = first.parent().map(Path::to_path_buf).unwrap_or_default();
            refract_core::unique_path(&dir.join("merged.pdf"))
        }
    };
    let opts = MergeOptions { fit: if a.a4 { PageFit::A4 } else { PageFit::Image } };
    let n = with_ctx(cancel, |ctx| refract_pdf::merge(&a.files, &out, &opts, ctx))?;
    eprintln!("{} {} files, {n} pages, {}", ui::green("merged"), a.files.len(), human_size(size(&out)));
    println!("{}", out.display());
    Ok(())
}

fn size(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

fn split(a: &PdfSplitArgs, cancel: &CancelToken) -> Result<()> {
    page_total(&a.file)?;
    let dir = match &a.out_dir {
        Some(d) => d.clone(),
        None => {
            let stem = a.file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let parent = a.file.parent().map(Path::to_path_buf).unwrap_or_default();
            refract_core::unique_path(&parent.join(format!("{stem}-split")))
        }
    };
    let mode = match &a.ranges {
        Some(r) => SplitMode::Ranges(r.clone()),
        None => SplitMode::EveryPage,
    };
    let files = with_ctx(cancel, |ctx| refract_pdf::split(&a.file, &dir, &mode, ctx))?;
    eprintln!("{} {} files in {}", ui::green("split into"), files.len(), dir.display());
    for f in files {
        println!("{}", f.display());
    }
    Ok(())
}

fn pages(a: &PdfPagesArgs, keep: bool) -> Result<()> {
    let total = page_total(&a.file)?;
    let list = refract_pdf::parse_pages(&a.pages, total)?;
    let slug = refract_pdf::pages_slug(&list);
    let out = target(&a.out, &a.file, &if keep { format!("-pages-{slug}") } else { format!("-without-{slug}") })?;
    if keep {
        refract_pdf::extract_pages(&a.file, &list, &out)?;
    } else {
        refract_pdf::delete_pages(&a.file, &list, &out)?;
    }
    let n = if keep { list.len() as u32 } else { total - list.len() as u32 };
    eprintln!("{} {n} pages, {}", ui::green(if keep { "extracted" } else { "deleted" }), human_size(size(&out)));
    println!("{}", out.display());
    Ok(())
}

fn rotate(a: &PdfRotateArgs) -> Result<()> {
    let total = page_total(&a.file)?;
    let list = a.pages.as_deref().map(|p| refract_pdf::parse_pages(p, total)).transpose()?;
    let out = target(&a.out, &a.file, "-rotated")?;
    let angle: i32 = a.angle.parse().map_err(|_| UsageError("--angle must be 90, 180 or 270".into()))?;
    refract_pdf::rotate(&a.file, list.as_deref(), angle, &out)?;
    eprintln!("{} {} page(s) by {angle} degrees", ui::green("rotated"), list.map_or(total as usize, |l| l.len()));
    println!("{}", out.display());
    Ok(())
}

fn ocr(a: &PdfOcrArgs, cancel: &CancelToken) -> Result<()> {
    if a.list_langs {
        let langs = refract_pdf::tesseract_langs()?;
        println!("{}", langs.join("\n"));
        return Ok(());
    }
    let file = a.file.as_ref().ok_or_else(|| UsageError("give a PDF file".into()))?;
    check_input(file)?;
    let out = target(&a.out, file, "-ocr")?;
    let opts = OcrOptions { lang: a.lang.clone(), dpi: a.dpi };
    let n = with_ctx(cancel, |ctx| refract_pdf::ocr(file, &out, &opts, ctx))?;
    eprintln!("{} {n} pages ({}), {}", ui::green("recognised"), a.lang, human_size(size(&out)));
    println!("{}", out.display());
    Ok(())
}

fn info(a: &PdfInfoArgs) -> Result<i32> {
    check_input(&a.file)?;
    let i = refract_pdf::info(&a.file)?;
    if a.json {
        println!("{}", serde_json::to_string_pretty(&i)?);
        return Ok(0);
    }
    let mm = |pt: f64| (pt * 25.4 / 72.0).round() as i64;
    println!("{}", bold(a.file.display()));
    println!("  pages       {}", i.pages);
    println!("  page size   {} x {} mm  {}", mm(i.width_pt), mm(i.height_pt), dim(paper_name(i.width_pt, i.height_pt)));
    println!("  version     PDF {}", i.version);
    println!("  size        {}", human_size(i.size_bytes));
    println!("  encrypted   {}", if i.encrypted { "yes (opened with an empty password)" } else { "no" });
    println!(
        "  text        {}",
        if i.has_text { "yes".to_string() } else { "no text found (a scan? try `refract pdf ocr`)".to_string() }
    );
    if let Some(t) = i.title {
        println!("  title       {t}");
    }
    Ok(0)
}

fn paper_name(w: f64, h: f64) -> String {
    let (a, b) = (w.min(h), w.max(h));
    let near = |x: f64, y: f64| (x - y).abs() < 3.0;
    let name = if near(a, 595.0) && near(b, 842.0) {
        "(A4)"
    } else if near(a, 612.0) && near(b, 792.0) {
        "(US Letter)"
    } else if near(a, 420.0) && near(b, 595.0) {
        "(A5)"
    } else {
        ""
    };
    name.to_string()
}
