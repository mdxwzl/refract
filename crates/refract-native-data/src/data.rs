//! Structured data formats via a `serde_json::Value` intermediate.

use crate::table::{Table, parse_delimited, write_delimited};
use crate::util::{decode_text, err};
use refract_core::{
    Availability, Backend, COST_NATIVE, Ctx, Edge, Error, Format, OptionSpec, Options, Result, StepRequest,
    edges_matrix,
};
use serde::Serialize;
use serde_json::{Map, Value};
use std::io::Cursor;
use std::path::PathBuf;

pub struct NativeData;

const FORMATS: &[&str] =
    &["json", "jsonl", "json5", "yaml", "toml", "xml", "ini", "plist", "ron", "msgpack", "cbor", "bson", "csv", "tsv"];

impl Backend for NativeData {
    fn id(&self) -> &'static str {
        "native-data"
    }
    fn name(&self) -> &'static str {
        "Built-in data converter"
    }
    fn availability(&self) -> Availability {
        Availability::Ready
    }
    fn edges(&self) -> Vec<Edge> {
        edges_matrix(FORMATS, FORMATS, COST_NATIVE)
    }
    fn options(&self, _from: &Format, to: &Format) -> Vec<OptionSpec> {
        let mut v = Vec::new();
        if matches!(to.id, "json" | "toml" | "ron" | "xml" | "yaml") {
            v.push(OptionSpec::bool("pretty", "Pretty print", true));
        }
        if matches!(to.id, "json" | "xml" | "ron") {
            v.push(OptionSpec::int("indent", "Indent width", 0, 8, 2));
        }
        if to.id == "xml" {
            v.push(
                OptionSpec::text("root", "Root element", "root", "root")
                    .help("Used when the data has no single top-level key")
                    .advanced(),
            );
        }
        v
    }
    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        ctx.check_cancel()?;
        let bytes = std::fs::read(req.input)?;
        let value = read_value(req.from.id, &bytes)?;
        ctx.progress(0.5);
        ctx.check_cancel()?;
        let out = write_value(req.to.id, &value, req.options)?;
        std::fs::write(req.output, out)?;
        Ok(vec![req.output.to_path_buf()])
    }
}

pub fn read_value(fmt: &str, bytes: &[u8]) -> Result<Value> {
    match fmt {
        "json" => serde_json::from_str(&decode_text(bytes)).map_err(err),
        "jsonl" => {
            let text = decode_text(bytes);
            let mut v = Vec::new();
            for (n, l) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
                v.push(serde_json::from_str::<Value>(l).map_err(|e| Error::other(format!("line {}: {e}", n + 1)))?);
            }
            Ok(Value::Array(v))
        }
        "json5" => json5::from_str(&decode_text(bytes)).map_err(err),
        "yaml" => serde_norway::from_str(&decode_text(bytes)).map_err(err),
        "toml" => {
            let v: toml::Value = toml::from_str(&decode_text(bytes)).map_err(err)?;
            Ok(toml_to_json(v))
        }
        "xml" => xml_to_value(&decode_text(bytes)),
        "ini" => {
            let ini = ini::Ini::load_from_str(&decode_text(bytes)).map_err(err)?;
            let mut root = Map::new();
            for (sec, props) in ini.iter() {
                let mut m = Map::new();
                for (k, v) in props.iter() {
                    m.insert(k.to_string(), Value::String(v.to_string()));
                }
                match sec {
                    None => root.extend(m),
                    Some(s) => {
                        root.insert(s.to_string(), Value::Object(m));
                    }
                }
            }
            Ok(Value::Object(root))
        }
        "plist" => {
            let v = plist::Value::from_reader(Cursor::new(bytes)).map_err(err)?;
            Ok(plist_to_json(v))
        }
        "ron" => ron::from_str(&decode_text(bytes)).map_err(err),
        "msgpack" => rmp_serde::from_slice(bytes).map_err(err),
        "cbor" => {
            let v: ciborium::Value = ciborium::from_reader(bytes).map_err(err)?;
            Ok(cbor_to_json(v))
        }
        "bson" => {
            let mut cur = Cursor::new(bytes);
            let mut docs = Vec::new();
            while (cur.position() as usize) < bytes.len() {
                let d = bson::Document::from_reader(&mut cur).map_err(err)?;
                docs.push(bson::Bson::Document(d).into_relaxed_extjson());
            }
            Ok(if docs.len() == 1 { docs.remove(0) } else { Value::Array(docs) })
        }
        "csv" => Ok(parse_delimited(&decode_text(bytes), b',', true)?.to_value()),
        "tsv" => Ok(parse_delimited(&decode_text(bytes), b'\t', true)?.to_value()),
        o => Err(Error::Unsupported(format!("cannot read {o}"))),
    }
}

fn json_string(v: &Value, pretty: bool, indent: usize) -> Result<String> {
    if !pretty {
        return serde_json::to_string(v).map_err(err);
    }
    let ind = " ".repeat(indent);
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(ind.as_bytes());
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    v.serialize(&mut ser).map_err(err)?;
    let mut s = String::from_utf8(buf).map_err(err)?;
    s.push('\n');
    Ok(s)
}

pub fn write_value(fmt: &str, v: &Value, opts: &Options) -> Result<Vec<u8>> {
    let pretty = opts.bool_or("pretty", true);
    let indent = opts.i64_or("indent", 2).clamp(0, 8) as usize;
    Ok(match fmt {
        "json" | "json5" => json_string(v, pretty, indent)?.into_bytes(),
        "jsonl" => {
            let mut s = String::new();
            match v {
                Value::Array(a) => {
                    for i in a {
                        s.push_str(&i.to_string());
                        s.push('\n');
                    }
                }
                o => {
                    s.push_str(&o.to_string());
                    s.push('\n');
                }
            }
            s.into_bytes()
        }
        "yaml" => serde_norway::to_string(v).map_err(err)?.into_bytes(),
        "toml" => {
            let t = json_to_toml(v);
            let t = match t {
                Some(toml::Value::Table(t)) => t,
                Some(other) => {
                    let mut t = toml::map::Map::new();
                    t.insert("value".into(), other);
                    t
                }
                None => toml::map::Map::new(),
            };
            let s = if pretty { toml::to_string_pretty(&t) } else { toml::to_string(&t) };
            s.map_err(err)?.into_bytes()
        }
        "xml" => value_to_xml(v, opts.str_or("root", "root"), pretty, indent)?.into_bytes(),
        "ini" => to_ini(v)?.into_bytes(),
        "plist" => {
            let p = json_to_plist(v).unwrap_or(plist::Value::Dictionary(plist::Dictionary::new()));
            let mut out = Vec::new();
            p.to_writer_xml(&mut out).map_err(err)?;
            out
        }
        "ron" => {
            let cfg = ron::ser::PrettyConfig::new().indentor(" ".repeat(indent));
            if pretty {
                ron::ser::to_string_pretty(v, cfg).map_err(err)?.into_bytes()
            } else {
                ron::to_string(v).map_err(err)?.into_bytes()
            }
        }
        "msgpack" => rmp_serde::to_vec_named(v).map_err(err)?,
        "cbor" => {
            let mut out = Vec::new();
            ciborium::into_writer(v, &mut out).map_err(err)?;
            out
        }
        "bson" => {
            let docs: Vec<&Value> = match v {
                Value::Array(a) if a.iter().all(serde_json::Value::is_object) && !a.is_empty() => a.iter().collect(),
                o => vec![o],
            };
            let mut out = Vec::new();
            for d in docs {
                let b = bson::Bson::try_from(d.clone()).map_err(err)?;
                let doc = match b {
                    bson::Bson::Document(d) => d,
                    other => {
                        let mut d = bson::Document::new();
                        d.insert("value", other);
                        d
                    }
                };
                doc.to_writer(&mut out).map_err(err)?;
            }
            out
        }
        "csv" => write_delimited(&Table::from_value(v), b',', true)?,
        "tsv" => write_delimited(&Table::from_value(v), b'\t', true)?,
        o => return Err(Error::Unsupported(format!("cannot write {o}"))),
    })
}

// ───────────── TOML ─────────────

fn toml_to_json(v: toml::Value) -> Value {
    match v {
        toml::Value::String(s) => Value::String(s),
        toml::Value::Integer(i) => Value::from(i),
        toml::Value::Float(f) => serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number),
        toml::Value::Boolean(b) => Value::Bool(b),
        toml::Value::Datetime(d) => Value::String(d.to_string()),
        toml::Value::Array(a) => Value::Array(a.into_iter().map(toml_to_json).collect()),
        toml::Value::Table(t) => Value::Object(t.into_iter().map(|(k, v)| (k, toml_to_json(v))).collect()),
    }
}

fn json_to_toml(v: &Value) -> Option<toml::Value> {
    Some(match v {
        Value::Null => return None,
        Value::Bool(b) => toml::Value::Boolean(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => toml::Value::Integer(i),
            None => toml::Value::Float(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => toml::Value::String(s.clone()),
        Value::Array(a) => toml::Value::Array(a.iter().filter_map(json_to_toml).collect()),
        Value::Object(m) => {
            toml::Value::Table(m.iter().filter_map(|(k, v)| json_to_toml(v).map(|t| (k.clone(), t))).collect())
        }
    })
}

// ───────────── plist ─────────────

fn plist_to_json(v: plist::Value) -> Value {
    match v {
        plist::Value::Array(a) => Value::Array(a.into_iter().map(plist_to_json).collect()),
        plist::Value::Dictionary(d) => Value::Object(d.into_iter().map(|(k, v)| (k, plist_to_json(v))).collect()),
        plist::Value::Boolean(b) => Value::Bool(b),
        plist::Value::Data(d) => {
            use base64::Engine;
            Value::String(base64::engine::general_purpose::STANDARD.encode(d))
        }
        plist::Value::Date(d) => Value::String(d.to_xml_format()),
        plist::Value::Real(f) => serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number),
        plist::Value::Integer(i) => match (i.as_signed(), i.as_unsigned()) {
            (Some(s), _) => Value::from(s),
            (_, Some(u)) => Value::from(u),
            _ => Value::Null,
        },
        plist::Value::String(s) => Value::String(s),
        plist::Value::Uid(u) => Value::from(u.get()),
        _ => Value::Null,
    }
}

fn json_to_plist(v: &Value) -> Option<plist::Value> {
    Some(match v {
        Value::Null => return None,
        Value::Bool(b) => plist::Value::Boolean(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => plist::Value::Integer(i.into()),
            None => plist::Value::Real(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => plist::Value::String(s.clone()),
        Value::Array(a) => plist::Value::Array(a.iter().filter_map(json_to_plist).collect()),
        Value::Object(m) => {
            let mut d = plist::Dictionary::new();
            for (k, v) in m {
                if let Some(p) = json_to_plist(v) {
                    d.insert(k.clone(), p);
                }
            }
            plist::Value::Dictionary(d)
        }
    })
}

// ───────────── CBOR ─────────────

fn cbor_to_json(v: ciborium::Value) -> Value {
    use ciborium::Value as C;
    match v {
        C::Integer(i) => {
            let n: i128 = i.into();
            if let Ok(x) = i64::try_from(n) {
                Value::from(x)
            } else if let Ok(x) = u64::try_from(n) {
                Value::from(x)
            } else {
                Value::from(n as f64)
            }
        }
        C::Bytes(b) => {
            use base64::Engine;
            Value::String(base64::engine::general_purpose::STANDARD.encode(b))
        }
        C::Float(f) => serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number),
        C::Text(s) => Value::String(s),
        C::Bool(b) => Value::Bool(b),
        C::Null => Value::Null,
        C::Tag(_, inner) => cbor_to_json(*inner),
        C::Array(a) => Value::Array(a.into_iter().map(cbor_to_json).collect()),
        C::Map(m) => Value::Object(
            m.into_iter()
                .map(|(k, v)| {
                    let key = match cbor_to_json(k) {
                        Value::String(s) => s,
                        o => o.to_string(),
                    };
                    (key, cbor_to_json(v))
                })
                .collect(),
        ),
        _ => Value::Null,
    }
}

// ───────────── INI ─────────────

fn scalar_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        o => o.to_string(),
    }
}

fn to_ini(v: &Value) -> Result<String> {
    let Value::Object(m) = v else {
        return Err(Error::Unsupported("INI output needs an object at the top level".into()));
    };
    let mut ini = ini::Ini::new();
    for (k, val) in m {
        if !val.is_object() {
            ini.with_general_section().set(k.clone(), scalar_text(val));
        }
    }
    for (k, val) in m {
        if let Value::Object(sec) = val {
            let mut s = ini.with_section(Some(k.clone()));
            for (kk, vv) in sec {
                s.set(kk.clone(), scalar_text(vv));
            }
        }
    }
    let mut out = Vec::new();
    ini.write_to(&mut out).map_err(err)?;
    String::from_utf8(out).map_err(err)
}

// ───────────── XML ─────────────
// Mapping: attributes → "@name", text of mixed elements → "#text", repeated siblings → arrays,
// empty elements → null, leaf elements → string.

struct Frame {
    name: String,
    attrs: Map<String, Value>,
    children: Map<String, Value>,
    text: String,
}

fn push_child(map: &mut Map<String, Value>, name: String, v: Value) {
    match map.get_mut(&name) {
        None => {
            map.insert(name, v);
        }
        Some(Value::Array(a)) => a.push(v),
        Some(existing) => {
            let prev = existing.take();
            *existing = Value::Array(vec![prev, v]);
        }
    }
}

fn finish(f: Frame) -> (String, Value) {
    let text = f.text.trim().to_string();
    let v = if f.attrs.is_empty() && f.children.is_empty() {
        if text.is_empty() { Value::Null } else { Value::String(text) }
    } else {
        let mut m = f.attrs;
        m.extend(f.children);
        if !text.is_empty() {
            m.insert("#text".into(), Value::String(text));
        }
        Value::Object(m)
    };
    (f.name, v)
}

fn xml_to_value(text: &str) -> Result<Value> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(text);
    let mut stack: Vec<Frame> = Vec::new();
    let mut root: Option<(String, Value)> = None;
    let start_frame = |e: &quick_xml::events::BytesStart| -> Result<Frame> {
        let name = e.name().as_ref().to_string();
        let mut attrs = Map::new();
        for a in e.attributes() {
            let a = a.map_err(err)?;
            let k = a.key.as_ref().to_string();
            let v = a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map_err(err)?.into_owned();
            attrs.insert(format!("@{k}"), Value::String(v));
        }
        Ok(Frame { name, attrs, children: Map::new(), text: String::new() })
    };
    fn close(stack: &mut Vec<Frame>, root: &mut Option<(String, Value)>, f: Frame) {
        let (name, v) = finish(f);
        match stack.last_mut() {
            Some(p) => push_child(&mut p.children, name, v),
            None => *root = Some((name, v)),
        }
    }
    loop {
        match reader.read_event().map_err(err)? {
            Event::Start(e) => stack.push(start_frame(&e)?),
            Event::Empty(e) => {
                let f = start_frame(&e)?;
                close(&mut stack, &mut root, f);
            }
            Event::End(_) => {
                if let Some(f) = stack.pop() {
                    close(&mut stack, &mut root, f);
                }
            }
            Event::Text(t) => {
                if let Some(f) = stack.last_mut() {
                    f.text.push_str(&t.xml_content(quick_xml::XmlVersion::Implicit1_0));
                }
            }
            Event::CData(t) => {
                if let Some(f) = stack.last_mut() {
                    f.text.push_str(&t.into_inner());
                }
            }
            Event::GeneralRef(r) => {
                if let Some(f) = stack.last_mut() {
                    let name = r.to_string();
                    if let Ok(Some(c)) = r.resolve_char_ref() {
                        f.text.push(c);
                    } else if let Some(s) = quick_xml::escape::resolve_predefined_entity(&name) {
                        f.text.push_str(s);
                    } else {
                        f.text.push_str(&format!("&{name};"));
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let (name, v) = root.ok_or_else(|| Error::other("XML document has no root element"))?;
    let mut m = Map::new();
    m.insert(name, v);
    Ok(Value::Object(m))
}

fn xml_name(s: &str) -> String {
    let mut o: String =
        s.chars().map(|c| if c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':') { c } else { '_' }).collect();
    if o.is_empty() || o.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '.')) {
        o.insert(0, '_');
    }
    o
}

fn value_to_xml(v: &Value, root: &str, pretty: bool, indent: usize) -> Result<String> {
    use quick_xml::Writer;
    let mut w = if pretty { Writer::new_with_indent(Vec::new(), b' ', indent) } else { Writer::new(Vec::new()) };
    w.write_event(quick_xml::events::Event::Decl(quick_xml::events::BytesDecl::new("1.0", Some("UTF-8"), None)))
        .map_err(err)?;
    match v {
        Value::Object(m)
            if m.len() == 1
                && !m.keys().next().is_some_and(|k| k.starts_with('@') || k == "#text")
                && !m.values().next().is_some_and(serde_json::Value::is_array) =>
        {
            let (k, val) = m.iter().next().unwrap();
            write_el(&mut w, &xml_name(k), val)?;
        }
        other => write_el(&mut w, &xml_name(root), other)?,
    }
    let mut s = String::from_utf8(w.into_inner()).map_err(err)?;
    s.push('\n');
    Ok(s)
}

fn write_el(w: &mut quick_xml::Writer<Vec<u8>>, name: &str, v: &Value) -> Result<()> {
    use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
    match v {
        Value::Array(a) => {
            for i in a {
                write_el(w, name, i)?;
            }
        }
        Value::Null => {
            w.write_event(Event::Empty(BytesStart::new(name))).map_err(err)?;
        }
        Value::Object(m) => {
            let mut start = BytesStart::new(name);
            for (k, val) in m {
                if let Some(a) = k.strip_prefix('@') {
                    start.push_attribute((xml_name(a).as_str(), scalar_text(val).as_str()));
                }
            }
            w.write_event(Event::Start(start)).map_err(err)?;
            if let Some(t) = m.get("#text") {
                w.write_event(Event::Text(BytesText::new(&scalar_text(t)))).map_err(err)?;
            }
            for (k, val) in m {
                if !k.starts_with('@') && k != "#text" {
                    write_el(w, &xml_name(k), val)?;
                }
            }
            w.write_event(Event::End(BytesEnd::new(name))).map_err(err)?;
        }
        scalar => {
            w.write_event(Event::Start(BytesStart::new(name))).map_err(err)?;
            w.write_event(Event::Text(BytesText::new(&scalar_text(scalar)))).map_err(err)?;
            w.write_event(Event::End(BytesEnd::new(name))).map_err(err)?;
        }
    }
    Ok(())
}
