use refract_core::{CancelToken, ConvertRequest, Engine, Options};
use std::path::{Path, PathBuf};

fn engine() -> Engine {
    Engine::new(crate::backends())
}

fn conv(e: &Engine, dir: &Path, from: &'static str, to: &'static str, input: &Path, opts: Options) -> PathBuf {
    let out = dir.join(format!("out-{from}-to-{to}.{}", refract_core::format::get(to).unwrap().primary_ext()));
    let req = ConvertRequest {
        input: input.to_path_buf(),
        output: out.clone(),
        from: Some(from),
        to,
        options: opts,
        overwrite: true,
    };
    let r = e.convert(&req, &|_| {}, &CancelToken::new()).unwrap_or_else(|err| panic!("{from}->{to}: {err}"));
    r.outputs[0].clone()
}

fn write(dir: &Path, name: &str, data: &[u8]) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, data).unwrap();
    p
}

#[test]
fn every_edge_uses_known_formats() {
    for b in crate::backends() {
        for e in b.edges() {
            assert!(refract_core::format::get(e.from).is_some(), "{} unknown from {}", b.id(), e.from);
            assert!(refract_core::format::get(e.to).is_some(), "{} unknown to {}", b.id(), e.to);
            assert_ne!(e.from, e.to);
        }
    }
}

#[test]
fn backend_ids_are_distinct() {
    let mut ids: Vec<_> = crate::backends().iter().map(|b| b.id()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), crate::backends().len());
}

#[test]
fn data_roundtrip_all_formats() {
    let e = engine();
    let d = tempfile::tempdir().unwrap();
    let src = write(d.path(), "a.json", br#"{"name":"x","n":3,"flag":true,"list":[1,2],"sub":{"k":"v"}}"#);
    let expect: serde_json::Value = serde_json::from_slice(&std::fs::read(&src).unwrap()).unwrap();
    // Formats that carry the full structure.
    for f in ["yaml", "toml", "json5", "ron", "msgpack", "cbor", "bson", "plist"] {
        let mid = conv(&e, d.path(), "json", f, &src, Options::new());
        let back = conv(&e, d.path(), f, "json", &mid, Options::new());
        let got: serde_json::Value = serde_json::from_slice(&std::fs::read(&back).unwrap()).unwrap();
        assert_eq!(got, expect, "via {f}");
    }
}

#[test]
fn xml_mapping() {
    let e = engine();
    let d = tempfile::tempdir().unwrap();
    let xml = write(
        d.path(),
        "a.xml",
        br#"<?xml version="1.0"?><lib name="L"><book id="1">A &amp; B</book><book id="2">C</book><empty/></lib>"#,
    );
    let j = conv(&e, d.path(), "xml", "json", &xml, Options::new());
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&j).unwrap()).unwrap();
    assert_eq!(v["lib"]["@name"], "L");
    assert_eq!(v["lib"]["book"][0]["#text"], "A & B");
    assert_eq!(v["lib"]["book"][1]["@id"], "2");
    let back = conv(&e, d.path(), "json", "xml", &j, Options::new());
    let again = conv(&e, d.path(), "xml", "json", &back, Options::new());
    let v2: serde_json::Value = serde_json::from_slice(&std::fs::read(&again).unwrap()).unwrap();
    assert_eq!(v, v2);
}

#[test]
fn ini_and_csv() {
    let e = engine();
    let d = tempfile::tempdir().unwrap();
    let ini = write(d.path(), "a.ini", b"top=1\n[sec]\nk=v\n");
    let j = conv(&e, d.path(), "ini", "json", &ini, Options::new());
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&j).unwrap()).unwrap();
    assert_eq!(v["sec"]["k"], "v");
    assert_eq!(v["top"], "1");
    let src = write(d.path(), "b.json", br#"[{"a":1,"b":{"c":"x"}},{"a":2,"b":{"c":"y,z"}}]"#);
    let csv = conv(&e, d.path(), "json", "csv", &src, Options::new());
    let text = std::fs::read_to_string(&csv).unwrap();
    assert!(text.starts_with("a,b.c\n1,x\n2,\"y,z\""), "{text}");
    let back = conv(&e, d.path(), "csv", "json", &csv, Options::new());
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&back).unwrap()).unwrap();
    assert_eq!(v[1]["a"], 2);
    assert_eq!(v[1]["b.c"], "y,z");
}

#[test]
fn table_xlsx_roundtrip_and_render() {
    let e = engine();
    let d = tempfile::tempdir().unwrap();
    let csv = write(d.path(), "t.csv", b"name,qty\napple,3\npear|x,4\n");
    let x = conv(&e, d.path(), "csv", "xlsx", &csv, Options::new());
    let j = conv(&e, d.path(), "xlsx", "json", &x, Options::new());
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&j).unwrap()).unwrap();
    assert_eq!(v[0]["name"], "apple");
    assert_eq!(v[1]["qty"], 4);
    let md = std::fs::read_to_string(conv(&e, d.path(), "csv", "md", &csv, Options::new())).unwrap();
    assert!(md.contains("| name | qty |") && md.contains("pear\\|x"));
    let html = std::fs::read_to_string(conv(&e, d.path(), "csv", "html", &csv, Options::new())).unwrap();
    assert!(html.contains("<td>apple</td>"));
    let tsv = std::fs::read_to_string(conv(&e, d.path(), "xlsx", "tsv", &x, Options::new())).unwrap();
    assert!(tsv.starts_with("name\tqty\napple\t3"));
}

#[test]
fn text_conversions() {
    let e = engine();
    let d = tempfile::tempdir().unwrap();
    let md = write(d.path(), "a.md", b"# Title\n\nSome *emph* and a | table\n\n- a\n- b\n");
    let html = std::fs::read_to_string(conv(&e, d.path(), "md", "html", &md, Options::new())).unwrap();
    assert!(html.contains("<h1>Title</h1>") && html.contains("<em>emph</em>") && html.contains("<!DOCTYPE html>"));
    let h = write(d.path(), "b.html", html.as_bytes());
    let txt = std::fs::read_to_string(conv(&e, d.path(), "html", "txt", &h, Options::new())).unwrap();
    assert!(txt.contains("Title") && txt.contains("emph"));
    let back = std::fs::read_to_string(conv(&e, d.path(), "html", "md", &h, Options::new())).unwrap();
    assert!(back.contains("Title"));
    let t = write(d.path(), "c.txt", b"a <b> & c");
    let th = std::fs::read_to_string(conv(&e, d.path(), "txt", "html", &t, Options::new())).unwrap();
    assert!(th.contains("a &lt;b&gt; &amp; c"));
}

fn make_tree(d: &Path) -> PathBuf {
    let root = d.join("tree");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("a.txt"), "hello").unwrap();
    std::fs::write(root.join("sub/b.txt"), "world").unwrap();
    root
}

fn make_zip(d: &Path) -> PathBuf {
    use std::io::Write;
    let tree = make_tree(d);
    let p = d.join("in.zip");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
    let o = zip::write::SimpleFileOptions::default();
    z.start_file("a.txt", o).unwrap();
    z.write_all(&std::fs::read(tree.join("a.txt")).unwrap()).unwrap();
    z.start_file("sub/b.txt", o).unwrap();
    z.write_all(b"world").unwrap();
    z.finish().unwrap();
    p
}

fn list_zip(p: &Path) -> Vec<(String, String)> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::fs::File::open(p).unwrap()).unwrap();
    let mut v = Vec::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        if f.is_dir() {
            continue;
        }
        let mut s = String::new();
        f.read_to_string(&mut s).unwrap();
        v.push((f.name().to_string(), s));
    }
    v.sort();
    v
}

#[test]
fn archive_roundtrips() {
    let e = engine();
    let d = tempfile::tempdir().unwrap();
    let zip = make_zip(d.path());
    let expect = vec![("a.txt".to_string(), "hello".to_string()), ("sub/b.txt".to_string(), "world".to_string())];
    for f in ["tar", "tar.gz", "tar.bz2", "tar.xz", "tar.zst", "7z"] {
        let mid = conv(&e, d.path(), "zip", f, &zip, Options::new());
        let back = conv(&e, d.path(), f, "zip", &mid, Options::new());
        assert_eq!(list_zip(&back), expect, "via {f}");
    }
    let cbz = conv(&e, d.path(), "zip", "cbz", &zip, Options::new());
    assert_eq!(list_zip(&cbz), expect);
}

#[test]
fn zip_slip_is_blocked() {
    use std::io::Write;
    let e = engine();
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("evil.zip");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
    let o = zip::write::SimpleFileOptions::default();
    z.start_file("../evil.txt", o).unwrap();
    z.write_all(b"x").unwrap();
    z.start_file("ok.txt", o).unwrap();
    z.write_all(b"y").unwrap();
    z.finish().unwrap();
    let out = conv(&e, d.path(), "zip", "tar", &p, Options::new());
    assert!(out.exists());
    assert!(!d.path().join("evil.txt").exists());
    assert!(!d.path().parent().unwrap().join("evil.txt").exists());
    assert!(crate::archive::safe_join(Path::new("/r"), "../x").is_none());
    assert!(crate::archive::safe_join(Path::new("/r"), "/abs").is_none());
}

#[test]
fn stream_compressors() {
    let e = engine();
    let d = tempfile::tempdir().unwrap();
    let raw = b"hello hello hello hello".repeat(100);
    let src = write(d.path(), "x.txt", &raw);
    let _ = src;
    // build a gz by hand
    use std::io::Write;
    let mut g = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    g.write_all(&raw).unwrap();
    let gz = write(d.path(), "x.gz", &g.finish().unwrap());
    let mut cur = gz;
    for f in ["bz2", "xz", "zst", "lz4", "gz"] {
        let from = refract_core::format::from_path(&cur).unwrap().id;
        cur = conv(&e, d.path(), from, f, &cur, Options::new());
    }
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(std::fs::File::open(&cur).unwrap()), &mut out)
        .unwrap();
    assert_eq!(out, raw);
}

const CUES: &str =
    "1\n00:00:01,000 --> 00:00:02,500\nHello <i>world</i>\n\n2\n00:00:03,000 --> 00:00:04,000\nLine one\nLine two\n\n";

#[test]
fn subtitle_roundtrips() {
    let e = engine();
    let d = tempfile::tempdir().unwrap();
    let srt = write(d.path(), "a.srt", CUES.as_bytes());
    let want = crate::subtitle::parse("srt", CUES, 25.0).unwrap();
    assert_eq!(want.len(), 2);
    assert_eq!(want[0].text, "Hello world");
    for f in ["vtt", "ass", "ssa", "sbv", "sub", "lrc", "ttml", "smi"] {
        let mid = conv(&e, d.path(), "srt", f, &srt, Options::new());
        let back = conv(&e, d.path(), f, "srt", &mid, Options::new());
        let got = crate::subtitle::parse("srt", &std::fs::read_to_string(&back).unwrap(), 25.0).unwrap();
        assert_eq!(got.len(), 2, "via {f}");
        let want2 = if f == "lrc" { "Line one Line two" } else { "Line one\nLine two" };
        assert_eq!(got[1].text, want2, "via {f}");
        assert!((got[0].start - 1000).abs() <= if f == "lrc" { 10 } else { 50 }, "via {f}: {}", got[0].start);
        if f != "lrc" {
            assert!((got[0].end - 2500).abs() <= 50, "via {f}: {}", got[0].end);
        }
    }
    let txt = std::fs::read_to_string(conv(&e, d.path(), "srt", "txt", &srt, Options::new())).unwrap();
    assert_eq!(txt, "Hello world\nLine one\nLine two\n");
}

fn cube() -> crate::mesh::Mesh {
    let positions: Vec<[f32; 3]> = (0..8).map(|i| [(i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2 & 1) as f32]).collect();
    let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    let mut indices = Vec::new();
    for q in quads {
        indices.push([q[0], q[1], q[2]]);
        indices.push([q[0], q[2], q[3]]);
    }
    crate::mesh::Mesh { positions, indices, ..Default::default() }
}

#[test]
fn mesh_roundtrips() {
    let e = engine();
    let d = tempfile::tempdir().unwrap();
    let m = cube();
    let obj = write(
        d.path(),
        "cube.obj",
        {
            let mut s = String::new();
            for p in &m.positions {
                s.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
            }
            for t in &m.indices {
                s.push_str(&format!("f {} {} {}\n", t[0] + 1, t[1] + 1, t[2] + 1));
            }
            s
        }
        .as_bytes(),
    );
    for f in ["stl", "ply", "off", "gltf", "glb"] {
        let mid = conv(&e, d.path(), "obj", f, &obj, Options::new());
        let back = conv(&e, d.path(), f, "obj", &mid, Options::new());
        let text = std::fs::read_to_string(&back).unwrap();
        assert_eq!(text.lines().filter(|l| l.starts_with("v ")).count(), 8, "via {f}");
        assert_eq!(text.lines().filter(|l| l.starts_with("f ")).count(), 12, "via {f}");
    }
    let opts = Options::new().with("ascii", "true");
    let stl = conv(&e, d.path(), "obj", "stl", &obj, opts);
    assert!(std::fs::read_to_string(stl).unwrap().starts_with("solid"));
}

#[test]
fn font_woff_roundtrip() {
    let e = engine();
    let d = tempfile::tempdir().unwrap();
    // Minimal synthetic sfnt with two small tables.
    let tables: [(&[u8; 4], Vec<u8>); 2] = [(b"head", vec![7u8; 54]), (b"maxp", vec![1u8; 6])];
    let mut data = Vec::new();
    data.extend_from_slice(&[0, 1, 0, 0, 0, 2, 0, 32, 0, 1, 0, 0]);
    let mut off = 12 + 32;
    for (tag, t) in &tables {
        data.extend_from_slice(*tag);
        data.extend_from_slice(&0u32.to_be_bytes());
        data.extend_from_slice(&(off as u32).to_be_bytes());
        data.extend_from_slice(&(t.len() as u32).to_be_bytes());
        off += t.len().div_ceil(4) * 4;
    }
    for (_, t) in &tables {
        data.extend_from_slice(t);
        while data.len() % 4 != 0 {
            data.push(0);
        }
    }
    let ttf = write(d.path(), "f.ttf", &data);
    let woff = conv(&e, d.path(), "ttf", "woff", &ttf, Options::new());
    let back = conv(&e, d.path(), "woff", "ttf", &woff, Options::new());
    assert_eq!(std::fs::read(back).unwrap(), data);
}

#[test]
fn cancel_is_honoured() {
    let e = engine();
    let d = tempfile::tempdir().unwrap();
    let src = write(d.path(), "a.json", b"[1]");
    let c = CancelToken::new();
    c.cancel();
    let req = ConvertRequest {
        input: src,
        output: d.path().join("o.yaml"),
        from: Some("json"),
        to: "yaml",
        options: Options::new(),
        overwrite: true,
    };
    assert!(e.convert(&req, &|_| {}, &c).is_err());
}

#[test]
fn bad_input_does_not_panic() {
    let e = engine();
    let d = tempfile::tempdir().unwrap();
    let src = write(d.path(), "bad.bin", &[0xff, 0x00, 0x13, 0x37, 0x80]);
    for (from, to) in [
        ("json", "yaml"),
        ("msgpack", "json"),
        ("cbor", "json"),
        ("bson", "json"),
        ("zip", "tar"),
        ("7z", "zip"),
        ("tar.gz", "zip"),
        ("ttf", "woff"),
        ("woff2", "ttf"),
        ("stl", "obj"),
        ("glb", "obj"),
        ("ply", "obj"),
        ("xlsx", "csv"),
        ("plist", "json"),
    ] {
        let req = ConvertRequest {
            input: src.clone(),
            output: d.path().join("o.out"),
            from: Some(from),
            to,
            options: Options::new(),
            overwrite: true,
        };
        let _ = e.convert(&req, &|_| {}, &CancelToken::new());
    }
}
