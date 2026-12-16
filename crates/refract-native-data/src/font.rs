//! Fonts: TTF/OTF ↔ WOFF/WOFF2, TTC extraction.

use crate::util::err;
use refract_core::{
    Availability, Backend, COST_NATIVE, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest, numbered_output,
};
use std::io::Write;
use std::path::PathBuf;

pub struct NativeFont;

fn u16be(b: &[u8], o: usize) -> Result<u16> {
    b.get(o..o + 2).map(|s| u16::from_be_bytes([s[0], s[1]])).ok_or_else(|| Error::other("truncated font"))
}
fn u32be(b: &[u8], o: usize) -> Result<u32> {
    b.get(o..o + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]])).ok_or_else(|| Error::other("truncated font"))
}

impl Backend for NativeFont {
    fn id(&self) -> &'static str {
        "native-font"
    }
    fn name(&self) -> &'static str {
        "Built-in fonts"
    }
    fn availability(&self) -> Availability {
        Availability::Ready
    }
    fn edges(&self) -> Vec<Edge> {
        let mut v = Vec::new();
        for s in ["ttf", "otf"] {
            for t in ["woff", "woff2"] {
                v.push(Edge::new(s, t, COST_NATIVE));
                v.push(Edge::new(t, s, COST_NATIVE));
            }
        }
        v.push(Edge::new("woff", "woff2", COST_NATIVE));
        v.push(Edge::new("woff2", "woff", COST_NATIVE));
        v.push(Edge::new("ttc", "ttf", COST_NATIVE).multi());
        v.push(Edge::new("ttc", "otf", COST_NATIVE).multi());
        v
    }
    fn options(&self, from: &Format, _to: &Format) -> Vec<OptionSpec> {
        if from.id == "ttc" {
            vec![
                OptionSpec::bool("all-fonts", "Extract every font", false)
                    .help("Otherwise only the first font is extracted"),
            ]
        } else {
            Vec::new()
        }
    }
    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        ctx.check_cancel()?;
        let data = std::fs::read(req.input)?;
        if req.from.id == "ttc" {
            let n = u32be(&data, 8).map_err(|_| Error::other("not a font collection"))? as usize;
            if !data.starts_with(b"ttcf") || n == 0 {
                return Err(Error::other("not a font collection"));
            }
            let count = if req.options.bool_or("all-fonts", false) { n } else { 1 };
            let mut outs = Vec::new();
            for i in 0..count {
                ctx.check_cancel()?;
                let off = u32be(&data, 12 + i * 4)? as usize;
                let font = extract_from_ttc(&data, off)?;
                let path = if count == 1 { req.output.to_path_buf() } else { numbered_output(req.output, i + 1) };
                std::fs::write(&path, font)?;
                outs.push(path);
            }
            return Ok(outs);
        }
        // Normalise to a plain sfnt.
        let sfnt = match req.from.id {
            "woff" => wuff::decompress_woff1(&data).map_err(|e| Error::other(format!("{e:?}")))?,
            "woff2" => wuff::decompress_woff2(&data).map_err(|e| Error::other(format!("{e:?}")))?,
            _ => data,
        };
        if sfnt.len() < 12 {
            return Err(Error::other("file is too small to be a font"));
        }
        let out = match req.to.id {
            "woff" => sfnt_to_woff1(&sfnt)?,
            "woff2" => ttf2woff2::encode(&sfnt, ttf2woff2::BrotliQuality::default()).map_err(err)?,
            _ => sfnt,
        };
        std::fs::write(req.output, out)?;
        Ok(vec![req.output.to_path_buf()])
    }
}

struct TableRec {
    tag: [u8; 4],
    checksum: u32,
    offset: usize,
    length: usize,
}

fn read_tables(data: &[u8], off: usize) -> Result<(u32, Vec<TableRec>)> {
    let flavor = u32be(data, off)?;
    let n = u16be(data, off + 4)? as usize;
    let mut v = Vec::with_capacity(n);
    for i in 0..n {
        let e = off + 12 + i * 16;
        let tag = data.get(e..e + 4).ok_or_else(|| Error::other("truncated font"))?;
        v.push(TableRec {
            tag: [tag[0], tag[1], tag[2], tag[3]],
            checksum: u32be(data, e + 4)?,
            offset: u32be(data, e + 8)? as usize,
            length: u32be(data, e + 12)? as usize,
        });
    }
    Ok((flavor, v))
}

fn table_data<'a>(data: &'a [u8], t: &TableRec) -> Result<&'a [u8]> {
    data.get(t.offset..t.offset.checked_add(t.length).ok_or_else(|| Error::other("bad table"))?)
        .ok_or_else(|| Error::other("font table out of range"))
}

fn extract_from_ttc(data: &[u8], off: usize) -> Result<Vec<u8>> {
    let (flavor, tables) = read_tables(data, off)?;
    let n = tables.len();
    let mut out = Vec::new();
    let search_range = (1u16 << (usize::BITS - 1 - n.max(1).leading_zeros())) * 16;
    let entry_selector = (n.max(1).ilog2()) as u16;
    out.extend_from_slice(&flavor.to_be_bytes());
    out.extend_from_slice(&(n as u16).to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&((n as u16 * 16).saturating_sub(search_range)).to_be_bytes());
    let pos = 12 + n * 16;
    let mut body = Vec::new();
    for t in &tables {
        let d = table_data(data, t)?;
        out.extend_from_slice(&t.tag);
        out.extend_from_slice(&t.checksum.to_be_bytes());
        out.extend_from_slice(&((pos + body.len()) as u32).to_be_bytes());
        out.extend_from_slice(&(t.length as u32).to_be_bytes());
        body.extend_from_slice(d);
        while body.len() % 4 != 0 {
            body.push(0);
        }
    }
    out.extend_from_slice(&body);
    Ok(out)
}

fn sfnt_to_woff1(data: &[u8]) -> Result<Vec<u8>> {
    if data.starts_with(b"ttcf") {
        return Err(Error::Unsupported("convert a collection to TTF first".into()));
    }
    let (flavor, mut tables) = read_tables(data, 0)?;
    tables.sort_by_key(|t| t.tag);
    let n = tables.len();
    let mut blobs: Vec<Vec<u8>> = Vec::with_capacity(n);
    for t in &tables {
        let d = table_data(data, t)?;
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        z.write_all(d)?;
        let c = z.finish()?;
        blobs.push(if c.len() < d.len() { c } else { d.to_vec() });
    }
    let dir_end = 44 + n * 20;
    let mut offsets = Vec::new();
    let mut pos = dir_end;
    for b in &blobs {
        offsets.push(pos);
        pos += b.len().div_ceil(4) * 4;
    }
    let total_sfnt: usize = 12 + n * 16 + tables.iter().map(|t| t.length.div_ceil(4) * 4).sum::<usize>();
    let mut out = Vec::with_capacity(pos);
    out.extend_from_slice(b"wOFF");
    out.extend_from_slice(&flavor.to_be_bytes());
    out.extend_from_slice(&(pos as u32).to_be_bytes());
    out.extend_from_slice(&(n as u16).to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    out.extend_from_slice(&(total_sfnt as u32).to_be_bytes());
    out.extend_from_slice(&[0, 1, 0, 0]); // font version 1.0
    out.extend_from_slice(&[0u8; 20]); // no metadata / private data
    for (i, t) in tables.iter().enumerate() {
        out.extend_from_slice(&t.tag);
        out.extend_from_slice(&(offsets[i] as u32).to_be_bytes());
        out.extend_from_slice(&(blobs[i].len() as u32).to_be_bytes());
        out.extend_from_slice(&(t.length as u32).to_be_bytes());
        out.extend_from_slice(&t.checksum.to_be_bytes());
    }
    for b in &blobs {
        out.extend_from_slice(b);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    Ok(out)
}
