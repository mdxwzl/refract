//! 3D meshes via a shared indexed triangle-mesh model (positions, optional normals / UVs).

use crate::util::{decode_text, err};
use refract_core::{
    Availability, Backend, COST_NATIVE, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest, edges_matrix,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct Native3d;

const FORMATS: &[&str] = &["obj", "stl", "ply", "off", "gltf", "glb"];

#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    /// Empty, or one per position.
    pub normals: Vec<[f32; 3]>,
    /// Empty, or one per position.
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<[u32; 3]>,
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn face_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let (u, v) = (sub(b, a), sub(c, a));
    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if l > 0.0 { [n[0] / l, n[1] / l, n[2] / l] } else { [0.0, 0.0, 0.0] }
}

impl Mesh {
    pub fn tri(&self, t: &[u32; 3]) -> Result<[[f32; 3]; 3]> {
        let g = |i: u32| self.positions.get(i as usize).copied().ok_or_else(|| Error::other("mesh index out of range"));
        Ok([g(t[0])?, g(t[1])?, g(t[2])?])
    }
    fn validate(&self) -> Result<()> {
        if self.indices.iter().flatten().any(|&i| i as usize >= self.positions.len()) {
            return Err(Error::other("mesh references a missing vertex"));
        }
        Ok(())
    }
}

impl Backend for Native3d {
    fn id(&self) -> &'static str {
        "native-3d"
    }
    fn name(&self) -> &'static str {
        "Built-in 3D meshes"
    }
    fn availability(&self) -> Availability {
        Availability::Ready
    }
    fn edges(&self) -> Vec<Edge> {
        edges_matrix(FORMATS, FORMATS, COST_NATIVE)
    }
    fn options(&self, _from: &Format, to: &Format) -> Vec<OptionSpec> {
        match to.id {
            "stl" | "ply" => vec![OptionSpec::bool("ascii", "ASCII output", false)],
            _ => Vec::new(),
        }
    }
    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        ctx.check_cancel()?;
        let mesh = read_mesh(req.from.id, req.input)?;
        mesh.validate()?;
        ctx.progress(0.5);
        ctx.check_cancel()?;
        let ascii = req.options.bool_or("ascii", false);
        let out = write_mesh(req.to.id, &mesh, ascii)?;
        std::fs::write(req.output, out)?;
        Ok(vec![req.output.to_path_buf()])
    }
}

fn read_mesh(fmt: &str, path: &Path) -> Result<Mesh> {
    match fmt {
        "obj" => parse_obj(&decode_text(&std::fs::read(path)?)),
        "stl" => parse_stl(&std::fs::read(path)?),
        "ply" => parse_ply(&std::fs::read(path)?),
        "off" => parse_off(&decode_text(&std::fs::read(path)?)),
        "gltf" | "glb" => parse_gltf(path),
        o => Err(Error::Unsupported(format!("cannot read {o}"))),
    }
}

fn write_mesh(fmt: &str, m: &Mesh, ascii: bool) -> Result<Vec<u8>> {
    match fmt {
        "obj" => Ok(write_obj(m).into_bytes()),
        "stl" => write_stl(m, ascii),
        "ply" => Ok(write_ply(m, ascii)),
        "off" => Ok(write_off(m).into_bytes()),
        "gltf" => Ok(write_gltf(m, false)?),
        "glb" => Ok(write_gltf(m, true)?),
        o => Err(Error::Unsupported(format!("cannot write {o}"))),
    }
}

// ───────────── OBJ ─────────────

fn parse_f<const N: usize>(parts: &[&str]) -> Option<[f32; N]> {
    let mut o = [0f32; N];
    for (i, slot) in o.iter_mut().enumerate() {
        *slot = parts.get(i)?.parse().ok()?;
    }
    Some(o)
}

fn parse_obj(text: &str) -> Result<Mesh> {
    let (mut v, mut vt, mut vn) = (Vec::<[f32; 3]>::new(), Vec::<[f32; 2]>::new(), Vec::<[f32; 3]>::new());
    let mut m = Mesh::default();
    let mut cache: HashMap<(usize, Option<usize>, Option<usize>), u32> = HashMap::new();
    let (mut has_uv, mut has_n) = (false, false);
    let mut verts: Vec<(usize, Option<usize>, Option<usize>)> = Vec::new();
    let mut faces: Vec<Vec<u32>> = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        let mut it = line.split_whitespace();
        let Some(kw) = it.next() else { continue };
        let rest: Vec<&str> = it.collect();
        match kw {
            "v" => v.push(parse_f::<3>(&rest).ok_or_else(|| Error::other("bad OBJ vertex"))?),
            "vt" => vt.push([
                rest.first().and_then(|s| s.parse().ok()).unwrap_or(0.0),
                rest.get(1).and_then(|s| s.parse().ok()).unwrap_or(0.0),
            ]),
            "vn" => vn.push(parse_f::<3>(&rest).ok_or_else(|| Error::other("bad OBJ normal"))?),
            "f" => {
                let mut face = Vec::new();
                for tok in rest {
                    let mut p = tok.split('/');
                    let idx = |s: Option<&str>, len: usize| -> Option<usize> {
                        let s = s.filter(|s| !s.is_empty())?;
                        let i: i64 = s.parse().ok()?;
                        let r = if i < 0 { len as i64 + i } else { i - 1 };
                        (r >= 0 && (r as usize) < len).then_some(r as usize)
                    };
                    let vi = idx(p.next(), v.len()).ok_or_else(|| Error::other("bad OBJ face index"))?;
                    let ti = idx(p.next(), vt.len());
                    let ni = idx(p.next(), vn.len());
                    has_uv |= ti.is_some();
                    has_n |= ni.is_some();
                    let key = (vi, ti, ni);
                    let id = *cache.entry(key).or_insert_with(|| {
                        verts.push(key);
                        (verts.len() - 1) as u32
                    });
                    face.push(id);
                }
                faces.push(face);
            }
            _ => {}
        }
    }
    for (vi, ti, ni) in &verts {
        m.positions.push(v[*vi]);
        if has_uv {
            m.uvs.push(ti.map_or([0.0; 2], |i| vt[i]));
        }
        if has_n {
            m.normals.push(ni.map_or([0.0; 3], |i| vn[i]));
        }
    }
    for f in faces {
        for k in 1..f.len().saturating_sub(1) {
            m.indices.push([f[0], f[k], f[k + 1]]);
        }
    }
    Ok(m)
}

fn write_obj(m: &Mesh) -> String {
    let mut s = String::from("# written by refract\n");
    for p in &m.positions {
        s.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
    }
    for t in &m.uvs {
        s.push_str(&format!("vt {} {}\n", t[0], t[1]));
    }
    for n in &m.normals {
        s.push_str(&format!("vn {} {} {}\n", n[0], n[1], n[2]));
    }
    let (hu, hn) = (!m.uvs.is_empty(), !m.normals.is_empty());
    for t in &m.indices {
        s.push('f');
        for &i in t {
            let i = i + 1;
            match (hu, hn) {
                (true, true) => s.push_str(&format!(" {i}/{i}/{i}")),
                (true, false) => s.push_str(&format!(" {i}/{i}")),
                (false, true) => s.push_str(&format!(" {i}//{i}")),
                (false, false) => s.push_str(&format!(" {i}")),
            }
        }
        s.push('\n');
    }
    s
}

// ───────────── STL ─────────────

fn parse_stl(data: &[u8]) -> Result<Mesh> {
    let mut cur = std::io::Cursor::new(data);
    let im = stl_io::read_stl(&mut cur).map_err(err)?;
    Ok(Mesh {
        positions: im.vertices.iter().map(|v| [v[0], v[1], v[2]]).collect(),
        indices: im.faces.iter().map(|f| [f.vertices[0] as u32, f.vertices[1] as u32, f.vertices[2] as u32]).collect(),
        ..Default::default()
    })
}

fn write_stl(m: &Mesh, ascii: bool) -> Result<Vec<u8>> {
    let mut tris = Vec::with_capacity(m.indices.len());
    for t in &m.indices {
        let [a, b, c] = m.tri(t)?;
        tris.push((face_normal(a, b, c), [a, b, c]));
    }
    if ascii {
        let mut s = String::from("solid refract\n");
        for (n, v) in &tris {
            s.push_str(&format!("  facet normal {} {} {}\n    outer loop\n", n[0], n[1], n[2]));
            for p in v {
                s.push_str(&format!("      vertex {} {} {}\n", p[0], p[1], p[2]));
            }
            s.push_str("    endloop\n  endfacet\n");
        }
        s.push_str("endsolid refract\n");
        return Ok(s.into_bytes());
    }
    let mut out = vec![0u8; 80];
    out[..7].copy_from_slice(b"refract");
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for (n, v) in &tris {
        for f in n.iter().chain(v.iter().flatten()) {
            out.extend_from_slice(&f.to_le_bytes());
        }
        out.extend_from_slice(&[0, 0]);
    }
    Ok(out)
}

// ───────────── PLY ─────────────

fn prop_f64(p: &ply_rs_bw::ply::Property) -> Option<f64> {
    use ply_rs_bw::ply::Property as P;
    Some(match p {
        P::Char(v) => *v as f64,
        P::UChar(v) => *v as f64,
        P::Short(v) => *v as f64,
        P::UShort(v) => *v as f64,
        P::Int(v) => *v as f64,
        P::UInt(v) => *v as f64,
        P::Float(v) => *v as f64,
        P::Double(v) => *v,
        _ => return None,
    })
}

fn prop_list(p: &ply_rs_bw::ply::Property) -> Option<Vec<i64>> {
    use ply_rs_bw::ply::Property as P;
    Some(match p {
        P::ListChar(v) => v.iter().map(|&x| x as i64).collect(),
        P::ListUChar(v) => v.iter().map(|&x| x as i64).collect(),
        P::ListShort(v) => v.iter().map(|&x| x as i64).collect(),
        P::ListUShort(v) => v.iter().map(|&x| x as i64).collect(),
        P::ListInt(v) => v.iter().map(|&x| x as i64).collect(),
        P::ListUInt(v) => v.iter().map(|&x| x as i64).collect(),
        _ => return None,
    })
}

fn parse_ply(data: &[u8]) -> Result<Mesh> {
    use ply_rs_bw::parser::Parser;
    use ply_rs_bw::ply::DefaultElement;
    let parser = Parser::<DefaultElement>::new();
    let mut cur = std::io::Cursor::new(data);
    let ply = parser.read_ply(&mut cur).map_err(err)?;
    let mut m = Mesh::default();
    let get = |e: &DefaultElement, k: &str| e.get(k).and_then(prop_f64).map(|x| x as f32);
    if let Some(vs) = ply.payload.get("vertex") {
        let has_n = vs.first().is_some_and(|e| e.contains_key("nx"));
        let has_uv = vs.first().is_some_and(|e| e.contains_key("s") || e.contains_key("u"));
        for e in vs {
            m.positions.push([get(e, "x").unwrap_or(0.0), get(e, "y").unwrap_or(0.0), get(e, "z").unwrap_or(0.0)]);
            if has_n {
                m.normals.push([get(e, "nx").unwrap_or(0.0), get(e, "ny").unwrap_or(0.0), get(e, "nz").unwrap_or(0.0)]);
            }
            if has_uv {
                m.uvs.push([get(e, "s").or(get(e, "u")).unwrap_or(0.0), get(e, "t").or(get(e, "v")).unwrap_or(0.0)]);
            }
        }
    }
    if let Some(fs) = ply.payload.get("face") {
        for e in fs {
            let Some(list) = e.get("vertex_indices").or(e.get("vertex_index")).and_then(prop_list) else { continue };
            let l: Vec<u32> = list.iter().filter(|&&i| i >= 0).map(|&i| i as u32).collect();
            for k in 1..l.len().saturating_sub(1) {
                m.indices.push([l[0], l[k], l[k + 1]]);
            }
        }
    }
    Ok(m)
}

fn write_ply(m: &Mesh, ascii: bool) -> Vec<u8> {
    let (hn, hu) = (!m.normals.is_empty(), !m.uvs.is_empty());
    let mut h = String::from("ply\n");
    h.push_str(if ascii { "format ascii 1.0\n" } else { "format binary_little_endian 1.0\n" });
    h.push_str("comment written by refract\n");
    h.push_str(&format!(
        "element vertex {}\nproperty float x\nproperty float y\nproperty float z\n",
        m.positions.len()
    ));
    if hn {
        h.push_str("property float nx\nproperty float ny\nproperty float nz\n");
    }
    if hu {
        h.push_str("property float s\nproperty float t\n");
    }
    h.push_str(&format!("element face {}\nproperty list uchar uint vertex_indices\nend_header\n", m.indices.len()));
    let mut out = h.into_bytes();
    for (i, p) in m.positions.iter().enumerate() {
        let mut f: Vec<f32> = p.to_vec();
        if hn {
            f.extend(m.normals[i]);
        }
        if hu {
            f.extend(m.uvs[i]);
        }
        if ascii {
            let line: Vec<String> = f.iter().map(std::string::ToString::to_string).collect();
            out.extend_from_slice(format!("{}\n", line.join(" ")).as_bytes());
        } else {
            for x in f {
                out.extend_from_slice(&x.to_le_bytes());
            }
        }
    }
    for t in &m.indices {
        if ascii {
            out.extend_from_slice(format!("3 {} {} {}\n", t[0], t[1], t[2]).as_bytes());
        } else {
            out.push(3);
            for i in t {
                out.extend_from_slice(&i.to_le_bytes());
            }
        }
    }
    out
}

// ───────────── OFF ─────────────

fn parse_off(text: &str) -> Result<Mesh> {
    let mut toks = text
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .flat_map(|l| l.split_whitespace());
    let first = toks.next().ok_or_else(|| Error::other("empty OFF file"))?;
    if !first.ends_with("OFF") {
        return Err(Error::other("missing OFF header"));
    }
    let mut next_num = |what: &str| -> Result<f64> {
        toks.next().and_then(|t| t.parse::<f64>().ok()).ok_or_else(|| Error::other(format!("bad OFF {what}")))
    };
    let (nv, nf) = (next_num("vertex count")? as usize, next_num("face count")? as usize);
    let _ne = next_num("edge count")?;
    let mut m = Mesh::default();
    for _ in 0..nv {
        m.positions.push([next_num("x")? as f32, next_num("y")? as f32, next_num("z")? as f32]);
    }
    for _ in 0..nf {
        let k = next_num("face size")? as usize;
        let mut f = Vec::with_capacity(k);
        for _ in 0..k {
            f.push(next_num("index")? as u32);
        }
        // Trailing per-face colour values are ignored only when absent; colours would break parsing,
        // so require plain faces.
        for j in 1..k.saturating_sub(1) {
            m.indices.push([f[0], f[j], f[j + 1]]);
        }
    }
    Ok(m)
}

fn write_off(m: &Mesh) -> String {
    let mut s = format!("OFF\n{} {} 0\n", m.positions.len(), m.indices.len());
    for p in &m.positions {
        s.push_str(&format!("{} {} {}\n", p[0], p[1], p[2]));
    }
    for t in &m.indices {
        s.push_str(&format!("3 {} {} {}\n", t[0], t[1], t[2]));
    }
    s
}

// ───────────── glTF ─────────────

fn parse_gltf(path: &Path) -> Result<Mesh> {
    use base64::Engine;
    let bytes = std::fs::read(path)?;
    let g = gltf::Gltf::from_slice(&bytes).map_err(err)?;
    let base = path.parent().unwrap_or_else(|| Path::new("."));
    let mut buffers: Vec<Vec<u8>> = Vec::new();
    for b in g.buffers() {
        let data = match b.source() {
            gltf::buffer::Source::Bin => g.blob.clone().ok_or_else(|| Error::other("glb has no binary chunk"))?,
            gltf::buffer::Source::Uri(uri) => {
                if let Some(rest) = uri.strip_prefix("data:") {
                    let (_, b64) = rest.split_once(',').ok_or_else(|| Error::other("bad data URI"))?;
                    base64::engine::general_purpose::STANDARD.decode(b64.trim()).map_err(err)?
                } else {
                    let rel = uri.replace("%20", " ");
                    if rel.contains("..") || Path::new(&rel).is_absolute() {
                        return Err(Error::other("glTF buffer path escapes the file's directory"));
                    }
                    std::fs::read(base.join(rel))?
                }
            }
        };
        buffers.push(data);
    }
    let mut m = Mesh::default();
    for mesh in g.meshes() {
        for prim in mesh.primitives() {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let r = prim.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
            let Some(pos) = r.read_positions() else { continue };
            let base_idx = m.positions.len() as u32;
            let pos: Vec<[f32; 3]> = pos.collect();
            let n = pos.len();
            let normals: Option<Vec<[f32; 3]>> = r.read_normals().map(std::iter::Iterator::collect);
            let uvs: Option<Vec<[f32; 2]>> = r.read_tex_coords(0).map(|t| t.into_f32().collect());
            m.positions.extend(pos);
            // Keep per-vertex attributes aligned: pad missing ones with zeros if any primitive has them.
            m.normals.extend(normals.unwrap_or_else(|| vec![[0.0; 3]; n]));
            m.uvs.extend(uvs.unwrap_or_else(|| vec![[0.0; 2]; n]));
            let idx: Vec<u32> = match r.read_indices() {
                Some(i) => i.into_u32().collect(),
                None => (0..n as u32).collect(),
            };
            for t in idx.chunks_exact(3) {
                m.indices.push([base_idx + t[0], base_idx + t[1], base_idx + t[2]]);
            }
        }
    }
    if m.normals.iter().all(|n| *n == [0.0; 3]) {
        m.normals.clear();
    }
    if m.uvs.iter().all(|t| *t == [0.0; 2]) {
        m.uvs.clear();
    }
    Ok(m)
}

fn write_gltf(m: &Mesh, binary: bool) -> Result<Vec<u8>> {
    use base64::Engine;
    use serde_json::json;
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut attrs = serde_json::Map::new();
    let mut add = |data: Vec<u8>,
                   target: u32,
                   comp: u32,
                   count: usize,
                   ty: &str,
                   minmax: Option<([f32; 3], [f32; 3])>|
     -> usize {
        let off = bin.len();
        views.push(json!({"buffer": 0, "byteOffset": off, "byteLength": data.len(), "target": target}));
        bin.extend_from_slice(&data);
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let mut a = json!({"bufferView": views.len() - 1, "componentType": comp, "count": count, "type": ty});
        if let Some((mn, mx)) = minmax {
            a["min"] = json!(mn);
            a["max"] = json!(mx);
        }
        accessors.push(a);
        accessors.len() - 1
    };
    let f32s = |it: &mut dyn Iterator<Item = f32>| it.flat_map(f32::to_le_bytes).collect::<Vec<u8>>();
    let mut mn = [f32::MAX; 3];
    let mut mx = [f32::MIN; 3];
    for p in &m.positions {
        for k in 0..3 {
            mn[k] = mn[k].min(p[k]);
            mx[k] = mx[k].max(p[k]);
        }
    }
    if m.positions.is_empty() {
        mn = [0.0; 3];
        mx = [0.0; 3];
    }
    let pos =
        add(f32s(&mut m.positions.iter().flatten().copied()), 34962, 5126, m.positions.len(), "VEC3", Some((mn, mx)));
    attrs.insert("POSITION".into(), json!(pos));
    if !m.normals.is_empty() {
        let a = add(f32s(&mut m.normals.iter().flatten().copied()), 34962, 5126, m.normals.len(), "VEC3", None);
        attrs.insert("NORMAL".into(), json!(a));
    }
    if !m.uvs.is_empty() {
        let a = add(f32s(&mut m.uvs.iter().flatten().copied()), 34962, 5126, m.uvs.len(), "VEC2", None);
        attrs.insert("TEXCOORD_0".into(), json!(a));
    }
    let idx_bytes: Vec<u8> = m.indices.iter().flatten().flat_map(|i| i.to_le_bytes()).collect();
    let idx = add(idx_bytes, 34963, 5125, m.indices.len() * 3, "SCALAR", None);
    let mut buffer = json!({"byteLength": bin.len()});
    if !binary {
        buffer["uri"] = json!(format!(
            "data:application/octet-stream;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(&bin)
        ));
    }
    let doc = json!({
        "asset": {"version": "2.0", "generator": "refract"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [{"attributes": attrs, "indices": idx, "mode": 4}]}],
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [buffer],
    });
    if !binary {
        return serde_json::to_vec_pretty(&doc).map_err(err);
    }
    let mut js = serde_json::to_vec(&doc).map_err(err)?;
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    let total = 12 + 8 + js.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    Ok(out)
}
