//! Page-level operations on whole documents.

use crate::pages::{format_pages, parse_groups};
use lopdf::{Document, Object, ObjectId, dictionary};
use refract_core::{Ctx, Error, Result};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const A4: (f64, f64) = (595.276, 841.89);
/// Page attributes a page may inherit from its ancestors in the page tree.
const INHERITED: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];

fn load(path: &Path) -> Result<Document> {
    let doc = Document::load(path).map_err(|e| {
        let m = e.to_string();
        let l = m.to_lowercase();
        if l.contains("password") || l.contains("decrypt") || l.contains("encrypt") {
            Error::other(format!("{} is password-protected; remove the password first", path.display()))
        } else {
            Error::other(format!("{} is not a readable PDF ({m})", path.display()))
        }
    })?;
    if doc.is_encrypted() {
        return Err(Error::other(format!("{} is password-protected; remove the password first", path.display())));
    }
    if doc.page_iter().next().is_none() {
        return Err(Error::other(format!("{} has no pages", path.display())));
    }
    Ok(doc)
}

/// Copy inherited attributes (resources, page box, rotation) onto each page so pages can move between trees.
fn flatten_inherited(doc: &mut Document) {
    let ids: Vec<ObjectId> = doc.page_iter().collect();
    for id in ids {
        let Ok(page) = doc.get_dictionary(id) else { continue };
        let mut missing: Vec<&[u8]> = INHERITED.iter().copied().filter(|k| !page.has(k)).collect();
        let mut parent = page.get(b"Parent").and_then(Object::as_reference).ok();
        let mut found: Vec<(Vec<u8>, Object)> = Vec::new();
        let mut depth = 0;
        while let Some(pid) = parent {
            if missing.is_empty() || depth > 64 {
                break;
            }
            let Ok(d) = doc.get_dictionary(pid) else { break };
            missing.retain(|k| match d.get(k) {
                Ok(v) => {
                    found.push((k.to_vec(), v.clone()));
                    false
                }
                Err(_) => true,
            });
            parent = d.get(b"Parent").and_then(Object::as_reference).ok();
            depth += 1;
        }
        if let Ok(page) = doc.get_dictionary_mut(id) {
            for (k, v) in found {
                page.set(k, v);
            }
        }
    }
}

fn page_ids(doc: &Document) -> Vec<ObjectId> {
    doc.page_iter().collect()
}

/// Make the document consist of exactly `keep` (1-based page numbers, in that order).
fn keep_pages(doc: &mut Document, keep: &[u32]) -> Result<()> {
    flatten_inherited(doc);
    let all = page_ids(doc);
    let total = all.len();
    let mut ids = Vec::with_capacity(keep.len());
    for n in keep {
        ids.push(*all.get((*n as usize).wrapping_sub(1)).ok_or_else(|| Error::other(format!("no page {n}")))?);
    }
    let root = doc
        .catalog()
        .and_then(|c| c.get(b"Pages").and_then(Object::as_reference))
        .map_err(|e| Error::other(format!("broken page tree: {e}")))?;
    for id in &ids {
        if let Ok(p) = doc.get_dictionary_mut(*id) {
            p.set("Parent", root);
        }
    }
    let kids: Vec<Object> = ids.iter().map(|i| Object::Reference(*i)).collect();
    let count = kids.len() as i64;
    let root_dict = doc.get_dictionary_mut(root).map_err(|e| Error::other(format!("broken page tree: {e}")))?;
    root_dict.set("Kids", kids);
    root_dict.set("Count", count);
    if ids.len() != total {
        // Bookmarks and open actions would point at pages that are gone.
        if let Ok(cat) = doc.catalog_mut() {
            cat.remove(b"Outlines");
            cat.remove(b"OpenAction");
        }
    }
    doc.prune_objects();
    Ok(())
}

fn save(doc: &mut Document, out: &Path) -> Result<()> {
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    doc.save(out).map_err(|e| Error::other(format!("could not write {}: {e}", out.display())))?;
    Ok(())
}

/// Number of pages in a PDF.
pub fn page_count(path: &Path) -> Result<u32> {
    Ok(load(path)?.page_iter().count() as u32)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfInfo {
    pub pages: u32,
    /// First page size in points (1/72 in), rotation applied.
    pub width_pt: f64,
    pub height_pt: f64,
    pub version: String,
    /// The file was protected (opened with the empty user password).
    pub encrypted: bool,
    /// Text extracted from the first pages; `false` suggests a scan that needs OCR.
    pub has_text: bool,
    pub title: Option<String>,
    pub size_bytes: u64,
}

fn decode_text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let u: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        String::from_utf16_lossy(&u)
    } else {
        String::from_utf8(bytes.to_vec()).unwrap_or_else(|_| bytes.iter().map(|b| *b as char).collect())
    }
}

pub fn info(path: &Path) -> Result<PdfInfo> {
    let mut doc = load(path)?;
    flatten_inherited(&mut doc);
    let ids = page_ids(&doc);
    let first = doc.get_dictionary(ids[0]).map_err(Error::other)?;
    let mb: Vec<f64> = first
        .get(b"MediaBox")
        .and_then(|o| o.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_float().ok().map(f64::from)).collect())
        .unwrap_or_default();
    let (mut w, mut h) = if mb.len() == 4 { ((mb[2] - mb[0]).abs(), (mb[3] - mb[1]).abs()) } else { A4 };
    let rot = first.get(b"Rotate").and_then(Object::as_i64).unwrap_or(0).rem_euclid(360);
    if rot == 90 || rot == 270 {
        std::mem::swap(&mut w, &mut h);
    }
    let title = doc
        .trailer
        .get(b"Info")
        .and_then(Object::as_reference)
        .and_then(|i| doc.get_dictionary(i))
        .ok()
        .and_then(|d| d.get(b"Title").ok())
        .and_then(|t| t.as_str().ok())
        .map(decode_text)
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    let has_text = (1..=ids.len().min(10) as u32)
        .any(|n| doc.extract_text(&[n]).map(|t| t.chars().any(|c| c.is_alphanumeric())).unwrap_or(false));
    Ok(PdfInfo {
        pages: ids.len() as u32,
        width_pt: (w * 10.0).round() / 10.0,
        height_pt: (h * 10.0).round() / 10.0,
        version: doc.version.clone(),
        encrypted: doc.was_encrypted(),
        has_text,
        title,
        size_bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
    })
}

/// How image pages get their size when merging.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageFit {
    /// Each page is as large as its image (at 150 DPI).
    #[default]
    Image,
    /// A4, portrait or landscape to match the image; the image is centred and scaled to fit.
    A4,
}

#[derive(Debug, Clone, Default)]
pub struct MergeOptions {
    pub fit: PageFit,
}

/// Merge PDFs and images (one page each) in the given order. Returns the page count.
pub fn merge(inputs: &[PathBuf], out: &Path, opts: &MergeOptions, ctx: &Ctx) -> Result<u32> {
    if inputs.is_empty() {
        return Err(Error::other("nothing to merge"));
    }
    let mut dest = Document::with_version("1.7");
    let mut next_id = 1u32;
    let mut pages: Vec<ObjectId> = Vec::new();
    for (i, input) in inputs.iter().enumerate() {
        ctx.check_cancel()?;
        let fmt = refract_core::detect::detect(input).map_err(|e| Error::other(format!("{}: {e}", input.display())))?;
        let src = if fmt.id == "pdf" {
            input.clone()
        } else if refract_native_media::imgio::read_formats().contains(&fmt.id) {
            let tmp = ctx.scratch.join(format!("merge-{i}.pdf"));
            std::fs::create_dir_all(ctx.scratch)?;
            let page = (opts.fit == PageFit::A4).then_some(A4);
            refract_native_media::image_to_pdf(input, fmt.id, &tmp, 150.0, page)?;
            tmp
        } else {
            return Err(Error::other(format!("{} is neither a PDF nor an image", input.display())));
        };
        let mut doc = load(&src)?;
        flatten_inherited(&mut doc);
        doc.renumber_objects_with(next_id);
        next_id = doc.max_id + 1;
        pages.extend(doc.page_iter());
        dest.objects.extend(doc.objects);
        ctx.progress((i + 1) as f32 / inputs.len() as f32 * 0.9);
    }
    dest.max_id = next_id - 1;
    let pages_id = dest.new_object_id();
    for id in &pages {
        if let Ok(p) = dest.get_dictionary_mut(*id) {
            p.set("Parent", pages_id);
        }
    }
    let count = pages.len() as u32;
    dest.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => pages.iter().map(|i| Object::Reference(*i)).collect::<Vec<_>>(),
            "Count" => count as i64,
        }),
    );
    let catalog = dest.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    dest.trailer.set("Root", catalog);
    dest.prune_objects();
    save(&mut dest, out)?;
    ctx.progress(1.0);
    Ok(count)
}

/// Write `pages` (in the order given) of `input` to `out`.
pub fn extract_pages(input: &Path, pages: &[u32], out: &Path) -> Result<()> {
    let mut doc = load(input)?;
    keep_pages(&mut doc, pages)?;
    save(&mut doc, out)
}

/// Write `input` without `pages` to `out`.
pub fn delete_pages(input: &Path, pages: &[u32], out: &Path) -> Result<()> {
    let mut doc = load(input)?;
    let total = doc.page_iter().count() as u32;
    let drop: HashSet<u32> = pages.iter().copied().collect();
    let keep: Vec<u32> = (1..=total).filter(|p| !drop.contains(p)).collect();
    if keep.is_empty() {
        return Err(Error::other("that would delete every page"));
    }
    keep_pages(&mut doc, &keep)?;
    save(&mut doc, out)
}

/// Rotate `pages` (all when `None`) clockwise by `angle` degrees (a multiple of 90).
pub fn rotate(input: &Path, pages: Option<&[u32]>, angle: i32, out: &Path) -> Result<()> {
    if angle % 90 != 0 {
        return Err(Error::InvalidOption { key: "angle".into(), message: "use 90, 180 or 270".into() });
    }
    let mut doc = load(input)?;
    flatten_inherited(&mut doc);
    let ids = page_ids(&doc);
    let which: HashSet<u32> = match pages {
        Some(p) => p.iter().copied().collect(),
        None => (1..=ids.len() as u32).collect(),
    };
    for (i, id) in ids.iter().enumerate() {
        if !which.contains(&(i as u32 + 1)) {
            continue;
        }
        if let Ok(p) = doc.get_dictionary_mut(*id) {
            let cur = p.get(b"Rotate").and_then(Object::as_i64).unwrap_or(0);
            p.set("Rotate", (cur + angle as i64).rem_euclid(360));
        }
    }
    save(&mut doc, out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitMode {
    EveryPage,
    /// `1-3,5,7-`: one file per comma-separated part.
    Ranges(String),
}

/// Split `input` into files in `out_dir` named `<stem>-<pages>.pdf`. Returns the files written.
pub fn split(input: &Path, out_dir: &Path, mode: &SplitMode, ctx: &Ctx) -> Result<Vec<PathBuf>> {
    let base = load(input)?;
    let total = base.page_iter().count() as u32;
    let groups: Vec<Vec<u32>> = match mode {
        SplitMode::EveryPage => (1..=total).map(|p| vec![p]).collect(),
        SplitMode::Ranges(spec) => parse_groups(spec, total)?,
    };
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into());
    let width = total.to_string().len();
    std::fs::create_dir_all(out_dir)?;
    let mut used = HashSet::new();
    let mut outs = Vec::new();
    for (i, group) in groups.iter().enumerate() {
        ctx.check_cancel()?;
        let label = if matches!(mode, SplitMode::EveryPage) {
            format!("{:0width$}", group[0])
        } else {
            format_pages(group).replace(',', "_")
        };
        let mut name = format!("{stem}-{label}.pdf");
        let mut n = 2;
        while !used.insert(name.clone()) {
            name = format!("{stem}-{label}-{n}.pdf");
            n += 1;
        }
        let out = out_dir.join(name);
        let mut doc = base.clone();
        keep_pages(&mut doc, group)?;
        save(&mut doc, &out)?;
        outs.push(out);
        ctx.progress((i + 1) as f32 / groups.len() as f32);
    }
    Ok(outs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::parse_pages;
    use lopdf::Stream;
    use refract_core::CancelToken;

    /// A PDF with `n` pages, page `i` drawing the text "Page i" (resources inherited from the Pages node).
    fn make_pdf(path: &Path, n: u32) {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" });
        let resources = doc.add_object(dictionary! { "Font" => dictionary! { "F1" => font } });
        let mut kids = Vec::new();
        for i in 1..=n {
            let content = format!("BT /F1 24 Tf 72 700 Td (Page {i}) Tj ET");
            let c = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
            kids.push(Object::Reference(
                doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id, "Contents" => c }),
            ));
        }
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => kids, "Count" => n as i64, "Resources" => resources,
                "MediaBox" => vec![0.into(), 0.into(), 300.into(), 400.into()],
            }),
        );
        let cat = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", cat);
        doc.save(path).unwrap();
    }

    fn texts(path: &Path) -> Vec<String> {
        let doc = Document::load(path).unwrap();
        (1..=doc.get_pages().len() as u32).map(|n| doc.extract_text(&[n]).unwrap().trim().to_string()).collect()
    }

    fn with_ctx<T>(f: impl FnOnce(&Ctx) -> T) -> T {
        let dir = tempfile::tempdir().unwrap();
        let noop = |_f: f32| {};
        let cancel = CancelToken::new();
        f(&Ctx::new(&noop, &cancel, dir.path()))
    }

    #[test]
    fn merge_keeps_order() {
        let d = tempfile::tempdir().unwrap();
        let (a, b, out) = (d.path().join("a.pdf"), d.path().join("b.pdf"), d.path().join("m.pdf"));
        make_pdf(&a, 2);
        make_pdf(&b, 3);
        let n = with_ctx(|c| merge(&[b.clone(), a.clone()], &out, &MergeOptions::default(), c)).unwrap();
        assert_eq!(n, 5);
        assert_eq!(texts(&out), ["Page 1", "Page 2", "Page 3", "Page 1", "Page 2"]);
        // Inherited page size survives the move to a new tree.
        assert_eq!(info(&out).unwrap().width_pt, 300.0);
    }

    #[test]
    fn merge_images() {
        let d = tempfile::tempdir().unwrap();
        let (a, img, out) = (d.path().join("a.pdf"), d.path().join("x.png"), d.path().join("m.pdf"));
        make_pdf(&a, 1);
        image::RgbImage::from_pixel(200, 100, image::Rgb([200, 30, 30])).save(&img).unwrap();
        let n = with_ctx(|c| merge(&[a.clone(), img.clone()], &out, &MergeOptions { fit: PageFit::A4 }, c)).unwrap();
        assert_eq!(n, 2);
        let doc = Document::load(&out).unwrap();
        let second = *doc.get_pages().get(&2).unwrap();
        let mb = doc.get_dictionary(second).unwrap().get(b"MediaBox").unwrap().as_array().unwrap().clone();
        assert!((mb[2].as_float().unwrap() - 841.89).abs() < 0.1, "landscape A4 for a wide image");
        // Fit-to-image: 200x100 px at 150 DPI.
        with_ctx(|c| merge(std::slice::from_ref(&img), &out, &MergeOptions::default(), c)).unwrap();
        let i = info(&out).unwrap();
        assert!((i.width_pt - 96.0).abs() < 0.2 && (i.height_pt - 48.0).abs() < 0.2);
    }

    #[test]
    fn extract_delete_rotate() {
        let d = tempfile::tempdir().unwrap();
        let (a, out) = (d.path().join("a.pdf"), d.path().join("o.pdf"));
        make_pdf(&a, 6);
        extract_pages(&a, &parse_pages("5,1-2", 6).unwrap(), &out).unwrap();
        assert_eq!(texts(&out), ["Page 5", "Page 1", "Page 2"]);
        delete_pages(&a, &[2, 3, 6], &out).unwrap();
        assert_eq!(texts(&out), ["Page 1", "Page 4", "Page 5"]);
        assert!(delete_pages(&a, &parse_pages("1-6", 6).unwrap(), &out).is_err());
        rotate(&a, Some(&[2]), 90, &out).unwrap();
        let doc = Document::load(&out).unwrap();
        let rot = |n: u32| {
            doc.get_dictionary(doc.get_pages()[&n]).unwrap().get(b"Rotate").and_then(Object::as_i64).unwrap_or(0)
        };
        assert_eq!((rot(1), rot(2)), (0, 90));
        rotate(&out, Some(&[2]), 270, &d.path().join("r.pdf")).unwrap();
        assert_eq!(info(&d.path().join("r.pdf")).unwrap().width_pt, 300.0);
        rotate(&a, None, 90, &out).unwrap();
        assert_eq!(info(&out).unwrap().width_pt, 400.0);
        assert!(rotate(&a, None, 45, &out).is_err());
    }

    #[test]
    fn split_modes() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("doc.pdf");
        make_pdf(&a, 5);
        let every = with_ctx(|c| split(&a, &d.path().join("e"), &SplitMode::EveryPage, c)).unwrap();
        assert_eq!(every.len(), 5);
        assert!(every[0].ends_with("doc-1.pdf"));
        assert_eq!(texts(&every[4]), ["Page 5"]);
        let r = with_ctx(|c| split(&a, &d.path().join("r"), &SplitMode::Ranges("1-2,4-".into()), c)).unwrap();
        assert_eq!(r.len(), 2);
        assert!(r[1].ends_with("doc-4-5.pdf"));
        assert_eq!(texts(&r[1]), ["Page 4", "Page 5"]);
    }

    #[test]
    fn info_reports() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a.pdf");
        make_pdf(&a, 3);
        let i = info(&a).unwrap();
        assert_eq!((i.pages, i.width_pt, i.height_pt, i.encrypted, i.has_text), (3, 300.0, 400.0, false, true));
        assert!(page_count(&d.path().join("missing.pdf")).is_err());
    }
}
