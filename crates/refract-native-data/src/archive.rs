//! Archives (zip, tar.*, 7z) and single-stream compressors (gz, bz2, xz, zst, lz4).

use crate::util::err;
use refract_core::{
    Availability, Backend, COST_NATIVE, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest, edges_matrix,
};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub struct NativeArchive;

const MULTI: &[&str] = &["zip", "7z", "tar", "tar.gz", "tar.bz2", "tar.xz", "tar.zst"];
const STREAM: &[&str] = &["gz", "bz2", "xz", "zst", "lz4"];

impl Backend for NativeArchive {
    fn id(&self) -> &'static str {
        "native-archive"
    }
    fn name(&self) -> &'static str {
        "Built-in archives & compression"
    }
    fn availability(&self) -> Availability {
        Availability::Ready
    }
    fn edges(&self) -> Vec<Edge> {
        let mut v = edges_matrix(MULTI, MULTI, COST_NATIVE);
        v.extend(edges_matrix(STREAM, STREAM, COST_NATIVE));
        // Zip-based containers are zips; renames.
        for f in ["jar", "apk", "cbz", "epub"] {
            v.push(Edge::new(f, "zip", COST_NATIVE));
        }
        v.push(Edge::new("zip", "cbz", COST_NATIVE));
        v.push(Edge::new("cb7", "7z", COST_NATIVE));
        v.push(Edge::new("7z", "cb7", COST_NATIVE));
        v.push(Edge::new("cbt", "tar", COST_NATIVE));
        v.push(Edge::new("tar", "cbt", COST_NATIVE));
        v
    }
    fn options(&self, _from: &Format, to: &Format) -> Vec<OptionSpec> {
        let max = match to.id {
            "tar.zst" | "zst" => 22,
            "tar.bz2" | "bz2" => 9,
            "7z" | "zip" | "tar.gz" | "gz" | "tar.xz" | "xz" => 9,
            _ => return Vec::new(),
        };
        vec![OptionSpec::int("compression-level", "Compression level", 1, max, default_level(to.id))]
    }
    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        ctx.check_cancel()?;
        let (from, to) = (req.from.id, req.to.id);
        let level = req.options.i64("compression-level");
        if STREAM.contains(&from) && STREAM.contains(&to) {
            recompress(req.input, from, req.output, to, level)?;
        } else if matches!(from, "jar" | "apk" | "cbz" | "epub" | "cb7" | "cbt") || matches!(to, "cbz" | "cb7" | "cbt")
        {
            std::fs::copy(req.input, req.output)?;
        } else {
            let dir = ctx.scratch.join("extract");
            std::fs::create_dir_all(&dir)?;
            extract(req.input, from, &dir, ctx)?;
            ctx.progress(0.5);
            pack(&dir, to, req.output, level, ctx)?;
        }
        Ok(vec![req.output.to_path_buf()])
    }
}

fn default_level(fmt: &str) -> i64 {
    match fmt {
        "tar.zst" | "zst" => 3,
        "tar.bz2" | "bz2" => 9,
        "7z" | "tar.xz" | "xz" => 6,
        _ => 6,
    }
}

// ───────────── single streams ─────────────

fn open_decoder(path: &Path, fmt: &str) -> Result<Box<dyn Read>> {
    let f = BufReader::new(File::open(path)?);
    Ok(match fmt {
        "gz" | "tar.gz" => Box::new(flate2::read::MultiGzDecoder::new(f)),
        "bz2" | "tar.bz2" => Box::new(bzip2::read::MultiBzDecoder::new(f)),
        "xz" | "tar.xz" => Box::new(liblzma::read::XzDecoder::new_multi_decoder(f)),
        "zst" | "tar.zst" => Box::new(zstd::stream::read::Decoder::new(f)?),
        "lz4" => Box::new(lz4_flex::frame::FrameDecoder::new(f)),
        "tar-plain" => Box::new(f),
        o => return Err(Error::Unsupported(format!("no decoder for {o}"))),
    })
}

/// Wraps `inner` in an encoder for `fmt`. The returned writer must be `finish`ed via [`Finish`].
fn with_encoder<R>(
    out: &Path,
    fmt: &str,
    level: Option<i64>,
    body: impl FnOnce(&mut dyn Write) -> Result<R>,
) -> Result<R> {
    let w = BufWriter::new(File::create(out)?);
    let lv = |max: i64| level.unwrap_or(default_level(fmt)).clamp(1, max) as u32;
    match fmt {
        "gz" | "tar.gz" => {
            let mut e = flate2::write::GzEncoder::new(w, flate2::Compression::new(lv(9)));
            let r = body(&mut e)?;
            e.finish()?.flush()?;
            Ok(r)
        }
        "bz2" | "tar.bz2" => {
            let mut e = bzip2::write::BzEncoder::new(w, bzip2::Compression::new(lv(9)));
            let r = body(&mut e)?;
            e.finish()?.flush()?;
            Ok(r)
        }
        "xz" | "tar.xz" => {
            let mut e = liblzma::write::XzEncoder::new(w, lv(9));
            let r = body(&mut e)?;
            e.finish()?.flush()?;
            Ok(r)
        }
        "zst" | "tar.zst" => {
            let mut e = zstd::stream::write::Encoder::new(w, lv(22) as i32)?;
            let r = body(&mut e)?;
            e.finish()?.flush()?;
            Ok(r)
        }
        "lz4" => {
            let mut e = lz4_flex::frame::FrameEncoder::new(w);
            let r = body(&mut e)?;
            e.finish().map_err(err)?.flush()?;
            Ok(r)
        }
        o => Err(Error::Unsupported(format!("no encoder for {o}"))),
    }
}

fn recompress(input: &Path, from: &str, output: &Path, to: &str, level: Option<i64>) -> Result<()> {
    let mut dec = open_decoder(input, from)?;
    with_encoder(output, to, level, |w| {
        std::io::copy(&mut dec, w)?;
        Ok(())
    })
}

// ───────────── multi-file archives ─────────────

/// Join an archive entry name onto `root`, refusing anything that would escape it.
pub fn safe_join(root: &Path, name: &str) -> Option<PathBuf> {
    let mut out = root.to_path_buf();
    let mut any = false;
    for c in Path::new(&name.replace('\\', "/")).components() {
        match c {
            Component::Normal(p) => {
                out.push(p);
                any = true;
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    any.then_some(out)
}

fn set_mtime(path: &Path, secs: i64) {
    if secs <= 0 {
        return;
    }
    let t: SystemTime = UNIX_EPOCH + Duration::from_secs(secs as u64);
    if let Ok(f) = File::options().write(true).open(path) {
        let _ = f.set_modified(t);
    }
}

fn extract(input: &Path, fmt: &str, dir: &Path, ctx: &Ctx) -> Result<()> {
    match fmt {
        "zip" => {
            let mut z = zip::ZipArchive::new(BufReader::new(File::open(input)?)).map_err(err)?;
            let n = z.len();
            for i in 0..n {
                ctx.check_cancel()?;
                ctx.progress(i as f32 / n.max(1) as f32 * 0.5);
                let mut e = z.by_index(i).map_err(err)?;
                let Some(dest) = safe_join(dir, e.name()) else {
                    tracing::warn!("skipping unsafe zip entry {:?}", e.name());
                    continue;
                };
                if e.is_dir() {
                    std::fs::create_dir_all(&dest)?;
                    continue;
                }
                if let Some(p) = dest.parent() {
                    std::fs::create_dir_all(p)?;
                }
                let mtime = e
                    .last_modified()
                    .and_then(|d| time::OffsetDateTime::try_from(d).ok())
                    .map(time::OffsetDateTime::unix_timestamp);
                {
                    let mut out = BufWriter::new(File::create(&dest)?);
                    std::io::copy(&mut e, &mut out)?;
                    out.flush()?;
                }
                if let Some(m) = mtime {
                    set_mtime(&dest, m);
                }
            }
            Ok(())
        }
        "7z" => {
            use sevenz_rust2::default_entry_extract_fn;
            let root = dir.to_path_buf();
            let r = sevenz_rust2::decompress_file_with_extract_fn(input, dir, |entry, rd, dest| {
                if ctx.is_cancelled() {
                    return Err(sevenz_rust2::Error::from(std::io::Error::other("cancelled")));
                }
                if safe_join(&root, entry.name()).is_none() || !dest.starts_with(&root) {
                    tracing::warn!("skipping unsafe 7z entry {:?}", entry.name());
                    return Ok(false);
                }
                default_entry_extract_fn(entry, rd, dest)
            });
            ctx.check_cancel()?;
            r.map_err(err)
        }
        tar_fmt => {
            let rd = open_decoder(input, tar_fmt_stream(tar_fmt))?;
            let mut ar = tar::Archive::new(rd);
            ar.set_preserve_mtime(true);
            for e in ar.entries()? {
                ctx.check_cancel()?;
                let mut e = e?;
                // `unpack_in` refuses paths escaping `dir` and returns false.
                if !e.unpack_in(dir)? {
                    tracing::warn!("skipped unsafe tar entry");
                }
            }
            Ok(())
        }
    }
}

fn tar_fmt_stream(fmt: &str) -> &str {
    if fmt == "tar" { "tar-plain" } else { fmt }
}

fn walk(dir: &Path, rel: &Path, out: &mut Vec<(PathBuf, PathBuf, bool)>) -> std::io::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<std::io::Result<_>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for e in entries {
        let p = e.path();
        let r = rel.join(e.file_name());
        let is_dir = e.file_type()?.is_dir();
        out.push((p.clone(), r.clone(), is_dir));
        if is_dir {
            walk(&p, &r, out)?;
        }
    }
    Ok(())
}

fn rel_name(p: &Path) -> String {
    p.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/")
}

fn pack(dir: &Path, fmt: &str, out: &Path, level: Option<i64>, ctx: &Ctx) -> Result<()> {
    let mut files = Vec::new();
    walk(dir, Path::new(""), &mut files)?;
    match fmt {
        "zip" => {
            let mut z = zip::ZipWriter::new(BufWriter::new(File::create(out)?));
            let lv = level.unwrap_or(6).clamp(1, 9);
            let n = files.len().max(1);
            for (i, (p, rel, is_dir)) in files.iter().enumerate() {
                ctx.check_cancel()?;
                ctx.progress(0.5 + i as f32 / n as f32 * 0.5);
                let mut opts = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated)
                    .compression_level(Some(lv))
                    .large_file(std::fs::metadata(p).is_ok_and(|m| m.len() > u32::MAX as u64));
                if let Ok(t) = std::fs::metadata(p).and_then(|m| m.modified()) {
                    let secs = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
                    if let Ok(odt) = time::OffsetDateTime::from_unix_timestamp(secs) {
                        if let Ok(dt) = zip::DateTime::try_from(odt) {
                            opts = opts.last_modified_time(dt);
                        }
                    }
                }
                let name = rel_name(rel);
                if *is_dir {
                    z.add_directory(name, opts).map_err(err)?;
                } else {
                    z.start_file(name, opts).map_err(err)?;
                    std::io::copy(&mut BufReader::new(File::open(p)?), &mut z)?;
                }
            }
            z.finish().map_err(err)?.flush()?;
            Ok(())
        }
        "7z" => {
            ctx.check_cancel()?;
            sevenz_rust2::compress_to_path(dir, out).map_err(err)
        }
        tar_fmt => {
            let stream = tar_fmt_stream(tar_fmt);
            let build = |w: &mut dyn Write| -> Result<()> {
                let mut b = tar::Builder::new(w);
                for (p, rel, is_dir) in &files {
                    ctx.check_cancel()?;
                    if *is_dir {
                        b.append_dir(rel, p)?;
                    } else {
                        b.append_path_with_name(p, rel)?;
                    }
                }
                b.finish()?;
                Ok(())
            };
            if stream == "tar-plain" {
                let mut w = BufWriter::new(File::create(out)?);
                build(&mut w)?;
                w.flush()?;
                Ok(())
            } else {
                with_encoder(out, stream, level, build)
            }
        }
    }
}
