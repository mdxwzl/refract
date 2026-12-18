//! Tabular model, CSV/TSV, spreadsheets (calamine / `rust_xlsxwriter`), HTML and Markdown tables.

use crate::util::{err, escape_html, read_text, write_file};
use refract_core::{
    Availability, Backend, COST_NATIVE, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest, edges_matrix,
};
use serde_json::{Map, Value};
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct Table {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

fn flatten(prefix: &str, v: &Value, out: &mut Vec<(String, Value)>) {
    match v {
        Value::Object(m) if !m.is_empty() => {
            for (k, v) in m {
                let key = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                flatten(&key, v, out);
            }
        }
        Value::Object(_) => out.push((prefix.to_string(), Value::String("{}".into()))),
        Value::Array(_) => out.push((prefix.to_string(), Value::String(v.to_string()))),
        _ => out.push((prefix.to_string(), v.clone())),
    }
}

impl Table {
    /// Build a table from a JSON-like value: array of objects (nested keys flattened with dots),
    /// array of arrays, array of scalars or a single object.
    pub fn from_value(v: &Value) -> Self {
        let items: Vec<&Value> = match v {
            Value::Array(a) => a.iter().collect(),
            other => vec![other],
        };
        let mut t = Self::default();
        if items.iter().all(|i| i.is_array()) && !items.is_empty() {
            let width = items.iter().map(|i| i.as_array().map_or(0, Vec::len)).max().unwrap_or(0);
            t.headers = (1..=width).map(|i| format!("col{i}")).collect();
            for i in items {
                let mut row: Vec<Value> = i.as_array().cloned().unwrap_or_default();
                row.resize(width, Value::Null);
                t.rows.push(row.into_iter().map(scalarize).collect());
            }
            return t;
        }
        let mut flat_rows: Vec<Vec<(String, Value)>> = Vec::new();
        let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for item in items {
            let mut flat = Vec::new();
            match item {
                Value::Object(_) => flatten("", item, &mut flat),
                other => flat.push(("value".to_string(), other.clone())),
            }
            for (k, _) in &flat {
                if !index.contains_key(k) {
                    index.insert(k.clone(), t.headers.len());
                    t.headers.push(k.clone());
                }
            }
            flat_rows.push(flat);
        }
        for flat in flat_rows {
            let mut row = vec![Value::Null; t.headers.len()];
            for (k, v) in flat {
                row[index[&k]] = v;
            }
            t.rows.push(row);
        }
        t
    }

    /// Array of objects keyed by header.
    pub fn to_value(&self) -> Value {
        let rows = self
            .rows
            .iter()
            .map(|r| {
                let mut m = Map::new();
                for (i, h) in self.headers.iter().enumerate() {
                    m.insert(h.clone(), r.get(i).cloned().unwrap_or(Value::Null));
                }
                Value::Object(m)
            })
            .collect();
        Value::Array(rows)
    }
}

fn scalarize(v: Value) -> Value {
    match v {
        Value::Array(_) | Value::Object(_) => Value::String(v.to_string()),
        o => o,
    }
}

pub fn cell_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        o => o.to_string(),
    }
}

/// Type-infer a CSV cell: ints, floats and booleans become JSON scalars.
pub fn infer(s: &str) -> Value {
    let t = s.trim();
    if t.is_empty() {
        return Value::String(String::new());
    }
    match t {
        "true" | "TRUE" | "True" => return Value::Bool(true),
        "false" | "FALSE" | "False" => return Value::Bool(false),
        _ => {}
    }
    let lead_zero = {
        let d = t.trim_start_matches('-');
        d.len() > 1 && d.starts_with('0') && !d.starts_with("0.")
    };
    if !lead_zero {
        if let Ok(i) = t.parse::<i64>() {
            return Value::from(i);
        }
        if t.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))
            && t.chars().any(|c| c.is_ascii_digit())
        {
            if let Ok(f) = t.parse::<f64>() {
                if let Some(n) = serde_json::Number::from_f64(f) {
                    return Value::Number(n);
                }
            }
        }
    }
    Value::String(s.to_string())
}

pub fn parse_delimited(text: &str, delimiter: u8, header: bool) -> Result<Table> {
    let mut rdr =
        csv::ReaderBuilder::new().delimiter(delimiter).has_headers(false).flexible(true).from_reader(text.as_bytes());
    let mut recs: Vec<Vec<String>> = Vec::new();
    for r in rdr.records() {
        let r = r.map_err(err)?;
        recs.push(r.iter().map(std::string::ToString::to_string).collect());
    }
    let width = recs.iter().map(Vec::len).max().unwrap_or(0);
    let mut t = Table::default();
    let mut iter = recs.into_iter();
    if header {
        if let Some(h) = iter.next() {
            t.headers = h;
        }
    }
    t.headers.resize(width, String::new());
    for (i, h) in t.headers.iter_mut().enumerate() {
        if h.is_empty() {
            *h = format!("col{}", i + 1);
        }
    }
    for mut r in iter {
        r.resize(width, String::new());
        t.rows.push(r.iter().map(|s| infer(s)).collect());
    }
    Ok(t)
}

pub fn write_delimited(t: &Table, delimiter: u8, header: bool) -> Result<Vec<u8>> {
    let mut w = csv::WriterBuilder::new().delimiter(delimiter).flexible(true).from_writer(Vec::new());
    if header {
        w.write_record(&t.headers).map_err(err)?;
    }
    for r in &t.rows {
        w.write_record(r.iter().map(cell_text)).map_err(err)?;
    }
    w.into_inner().map_err(err)
}

fn excel_serial_to_string(serial: f64) -> String {
    let days = serial.floor();
    let secs = ((serial - days) * 86400.0).round() as i64;
    // days since 1899-12-30 -> civil date
    let z = days as i64 + 719468 - 25569;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    if secs == 0 {
        format!("{y:04}-{m:02}-{d:02}")
    } else {
        format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    }
}

fn read_workbook(path: &Path, sheet: Option<&str>) -> Result<Table> {
    use calamine::{Data, Reader, open_workbook_auto};
    let mut wb = open_workbook_auto(path).map_err(err)?;
    let names = wb.sheet_names();
    let name = match sheet {
        None | Some("") => names.first().cloned().ok_or_else(|| Error::other("workbook has no sheets"))?,
        Some(s) => match s.parse::<usize>() {
            Ok(i) if i >= 1 && i <= names.len() && !names.iter().any(|n| n == s) => names[i - 1].clone(),
            _ => names
                .iter()
                .find(|n| n.as_str() == s)
                .cloned()
                .ok_or_else(|| Error::other(format!("sheet '{s}' not found (available: {})", names.join(", "))))?,
        },
    };
    let range = wb.worksheet_range(&name).map_err(err)?;
    let mut t = Table::default();
    let mut rows: Vec<Vec<Value>> = range
        .rows()
        .map(|r| {
            r.iter()
                .map(|c| match c {
                    Data::Empty => Value::Null,
                    Data::String(s) => Value::String(s.clone()),
                    Data::Float(f) => {
                        if f.fract() == 0.0 && f.abs() < 9e15 {
                            Value::from(*f as i64)
                        } else {
                            serde_json::Number::from_f64(*f).map_or(Value::Null, Value::Number)
                        }
                    }
                    Data::Int(i) => Value::from(*i),
                    Data::Bool(b) => Value::Bool(*b),
                    Data::DateTime(d) => Value::String(excel_serial_to_string(d.as_f64())),
                    Data::DateTimeIso(s) | Data::DurationIso(s) => Value::String(s.clone()),
                    Data::Error(e) => Value::String(format!("{e:?}")),
                })
                .collect()
        })
        .collect();
    if rows.is_empty() {
        return Ok(t);
    }
    let first = rows.remove(0);
    t.headers = first
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let s = cell_text(v);
            if s.is_empty() { format!("col{}", i + 1) } else { s }
        })
        .collect();
    t.rows = rows;
    Ok(t)
}

fn write_xlsx(t: &Table, path: &Path, header: bool) -> Result<()> {
    use rust_xlsxwriter::{Format, Workbook};
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    let bold = Format::new().set_bold();
    let mut r0: u32 = 0;
    if header {
        for (c, h) in t.headers.iter().enumerate() {
            ws.write_string_with_format(0, c as u16, h, &bold).map_err(err)?;
        }
        r0 = 1;
    }
    for (r, row) in t.rows.iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            let (rr, cc) = (r as u32 + r0, c as u16);
            match v {
                Value::Null => continue,
                Value::Bool(b) => ws.write_boolean(rr, cc, *b),
                Value::Number(n) => ws.write_number(rr, cc, n.as_f64().unwrap_or(0.0)),
                Value::String(s) => ws.write_string(rr, cc, s),
                o => ws.write_string(rr, cc, o.to_string()),
            }
            .map_err(err)?;
        }
    }
    ws.autofit();
    wb.save(path).map_err(err)
}

fn to_html(t: &Table, header: bool) -> String {
    let mut s = String::from(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>Table</title>\n<style>\
body{font-family:system-ui,sans-serif;margin:2rem}table{border-collapse:collapse}\
th,td{border:1px solid #ccc;padding:.35rem .7rem;text-align:left}th{background:#f3f3f3}\
tr:nth-child(even) td{background:#fafafa}</style></head>\n<body>\n<table>\n",
    );
    if header {
        s.push_str("<thead><tr>");
        for h in &t.headers {
            s.push_str(&format!("<th>{}</th>", escape_html(h)));
        }
        s.push_str("</tr></thead>\n");
    }
    s.push_str("<tbody>\n");
    for r in &t.rows {
        s.push_str("<tr>");
        for c in r {
            s.push_str(&format!("<td>{}</td>", escape_html(&cell_text(c))));
        }
        s.push_str("</tr>\n");
    }
    s.push_str("</tbody>\n</table>\n</body></html>\n");
    s
}

fn md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace("\r\n", "<br>").replace(['\n', '\r'], "<br>")
}

fn to_md(t: &Table) -> String {
    let mut s = String::new();
    let row = |cells: Vec<String>| format!("| {} |\n", cells.join(" | "));
    s.push_str(&row(t.headers.iter().map(|h| md_cell(h)).collect()));
    s.push_str(&row(t.headers.iter().map(|_| "---".to_string()).collect()));
    for r in &t.rows {
        let mut cells: Vec<String> = r.iter().map(|c| md_cell(&cell_text(c))).collect();
        cells.resize(t.headers.len(), String::new());
        s.push_str(&row(cells));
    }
    s
}

pub struct NativeTable;

const SRC: &[&str] = &["csv", "tsv", "xlsx", "xls", "xlsb", "ods", "json", "jsonl"];
const DST: &[&str] = &["csv", "tsv", "xlsx", "json", "jsonl", "html", "md"];

impl Backend for NativeTable {
    fn id(&self) -> &'static str {
        "native-table"
    }
    fn name(&self) -> &'static str {
        "Built-in spreadsheets & tables"
    }
    fn availability(&self) -> Availability {
        Availability::Ready
    }
    fn edges(&self) -> Vec<Edge> {
        edges_matrix(SRC, DST, COST_NATIVE)
            .into_iter()
            .filter(|e| !(matches!(e.from, "json" | "jsonl") && matches!(e.to, "json" | "jsonl")))
            .collect()
    }
    fn options(&self, from: &Format, to: &Format) -> Vec<OptionSpec> {
        let mut v = Vec::new();
        if matches!(from.id, "xlsx" | "xls" | "xlsb" | "ods") {
            v.push(
                OptionSpec::text("sheet", "Sheet", "", "name or 1-based index")
                    .help("Which sheet to read (default: first)"),
            );
        }
        if matches!(from.id, "csv" | "tsv" | "xlsx" | "xls" | "xlsb" | "ods")
            || matches!(to.id, "csv" | "tsv" | "xlsx" | "html")
        {
            v.push(OptionSpec::bool("header", "First row is a header", true));
        }
        if to.id == "csv" {
            v.push(OptionSpec::text("delimiter", "Delimiter", ",", ",").help("Field delimiter for CSV output"));
        }
        if from.id == "csv" {
            v.push(OptionSpec::text("delimiter", "Delimiter", ",", ",").help("Field delimiter of the CSV input"));
        }
        v
    }
    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<std::path::PathBuf>> {
        ctx.check_cancel()?;
        let t = load_table(req, true)?;
        ctx.progress(0.5);
        ctx.check_cancel()?;
        let header = req.options.bool_or("header", true);
        match req.to.id {
            "csv" => write_file(req.output, &write_delimited(&t, delim(req)?, header)?)?,
            "tsv" => write_file(req.output, &write_delimited(&t, b'\t', header)?)?,
            "xlsx" => write_xlsx(&t, req.output, header)?,
            "json" => write_file(req.output, &serde_json::to_vec_pretty(&t.to_value()).map_err(err)?)?,
            "jsonl" => {
                let mut s = String::new();
                if let Value::Array(a) = t.to_value() {
                    for v in a {
                        s.push_str(&v.to_string());
                        s.push('\n');
                    }
                }
                write_file(req.output, s.as_bytes())?;
            }
            "html" => write_file(req.output, to_html(&t, header).as_bytes())?,
            "md" => write_file(req.output, to_md(&t).as_bytes())?,
            other => return Err(Error::Unsupported(format!("native-table cannot write {other}"))),
        }
        Ok(vec![req.output.to_path_buf()])
    }
}

fn delim(req: &StepRequest) -> Result<u8> {
    match req.options.str("delimiter") {
        None | Some("") => Ok(b','),
        Some("\\t") | Some("tab") => Ok(b'\t'),
        Some(s) if s.len() == 1 => Ok(s.as_bytes()[0]),
        Some(s) => {
            Err(Error::InvalidOption { key: "delimiter".into(), message: format!("'{s}' must be a single character") })
        }
    }
}

pub fn load_table(req: &StepRequest, honor_header: bool) -> Result<Table> {
    let header = !honor_header || req.options.bool_or("header", true);
    match req.from.id {
        "csv" => parse_delimited(&read_text(req.input)?, delim(req)?, header),
        "tsv" => parse_delimited(&read_text(req.input)?, b'\t', header),
        "xlsx" | "xls" | "xlsb" | "ods" => {
            let mut t = read_workbook(req.input, req.options.str("sheet"))?;
            if !header {
                let hs: Vec<Value> = t.headers.iter().cloned().map(Value::String).collect();
                t.rows.insert(0, hs);
                t.headers = (1..=t.headers.len()).map(|i| format!("col{i}")).collect();
            }
            Ok(t)
        }
        "json" => Ok(Table::from_value(&serde_json::from_str(&read_text(req.input)?).map_err(err)?)),
        "jsonl" => {
            let text = read_text(req.input)?;
            let mut vals = Vec::new();
            for l in text.lines().filter(|l| !l.trim().is_empty()) {
                vals.push(serde_json::from_str::<Value>(l).map_err(err)?);
            }
            Ok(Table::from_value(&Value::Array(vals)))
        }
        other => Err(Error::Unsupported(format!("native-table cannot read {other}"))),
    }
}
