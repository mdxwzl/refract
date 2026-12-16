//! Subtitle formats via a common cue model.

use crate::util::{err, escape_html, read_text};
use refract_core::{
    Availability, Backend, COST_LOSSY_PENALTY, COST_NATIVE, Ctx, Edge, Error, Format, OptionSpec, Result, StepRequest,
    edges_matrix,
};
use std::path::PathBuf;

pub struct NativeSubtitle;

const FORMATS: &[&str] = &["srt", "vtt", "ass", "ssa", "sbv", "sub", "lrc", "ttml", "smi"];

#[derive(Debug, Clone, PartialEq)]
pub struct Cue {
    pub start: i64, // ms
    pub end: i64,   // ms
    pub text: String,
}

impl Backend for NativeSubtitle {
    fn id(&self) -> &'static str {
        "native-subtitle"
    }
    fn name(&self) -> &'static str {
        "Built-in subtitles"
    }
    fn availability(&self) -> Availability {
        Availability::Ready
    }
    fn edges(&self) -> Vec<Edge> {
        let mut v = edges_matrix(FORMATS, FORMATS, COST_NATIVE);
        for f in FORMATS {
            v.push(Edge::new(f, "txt", COST_NATIVE + COST_LOSSY_PENALTY));
        }
        v
    }
    fn options(&self, from: &Format, to: &Format) -> Vec<OptionSpec> {
        if from.id == "sub" || to.id == "sub" {
            vec![
                OptionSpec::float("fps", "Frame rate", 1.0, 120.0, 23.976)
                    .help("MicroDVD stores frame numbers, not times"),
            ]
        } else {
            Vec::new()
        }
    }
    fn convert(&self, req: &StepRequest, ctx: &Ctx) -> Result<Vec<PathBuf>> {
        ctx.check_cancel()?;
        let fps = req.options.f64_or("fps", 23.976).clamp(1.0, 120.0);
        let text = read_text(req.input)?;
        let cues = parse(req.from.id, &text, fps)?;
        let out = write(req.to.id, &cues, fps)?;
        std::fs::write(req.output, out)?;
        Ok(vec![req.output.to_path_buf()])
    }
}

pub fn parse(fmt: &str, text: &str, fps: f64) -> Result<Vec<Cue>> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = match fmt {
        "srt" | "vtt" | "sbv" => parse_blocks(&text, fmt),
        "ass" | "ssa" => parse_ass(&text),
        "sub" => parse_microdvd(&text, fps),
        "lrc" => parse_lrc(&text),
        "ttml" => parse_ttml(&text)?,
        "smi" => parse_smi(&text),
        o => return Err(Error::Unsupported(format!("cannot read {o} subtitles"))),
    };
    cues.retain(|c| !c.text.trim().is_empty());
    cues.sort_by_key(|c| (c.start, c.end));
    Ok(cues)
}

pub fn write(fmt: &str, cues: &[Cue], fps: f64) -> Result<String> {
    Ok(match fmt {
        "srt" => write_srt(cues),
        "vtt" => write_vtt(cues),
        "sbv" => write_sbv(cues),
        "ass" => write_ass(cues, true),
        "ssa" => write_ass(cues, false),
        "sub" => cues
            .iter()
            .map(|c| {
                format!(
                    "{{{}}}{{{}}}{}\n",
                    (c.start as f64 * fps / 1000.0).round() as i64,
                    (c.end as f64 * fps / 1000.0).round() as i64,
                    c.text.replace('\n', "|")
                )
            })
            .collect(),
        "lrc" => cues
            .iter()
            .map(|c| {
                format!(
                    "[{:02}:{:02}.{:02}]{}\n",
                    c.start / 60000,
                    c.start / 1000 % 60,
                    c.start % 1000 / 10,
                    c.text.replace('\n', " ")
                )
            })
            .collect(),
        "ttml" => write_ttml(cues),
        "smi" => write_smi(cues),
        "txt" => {
            let mut s = cues.iter().map(|c| c.text.clone()).collect::<Vec<_>>().join("\n");
            s.push('\n');
            s
        }
        o => return Err(Error::Unsupported(format!("cannot write {o} subtitles"))),
    })
}

// ───────────── helpers ─────────────

/// Strip `<tag>` and `{\override}` styling, keeping the text.
fn strip_markup(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth_angle = false;
    let mut depth_brace = false;
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '<' if !depth_brace && chars.get(i + 1).is_some_and(|n| n.is_alphabetic() || *n == '/') => {
                depth_angle = true
            }
            '>' if depth_angle => depth_angle = false,
            '{' if !depth_angle => depth_brace = true,
            '}' if depth_brace => depth_brace = false,
            _ if depth_angle || depth_brace => {}
            _ => out.push(c),
        }
    }
    out.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ").replace("&quot;", "\"")
}

/// Parse `[H:]MM:SS[.,]mmm` (also `SS.cc` fractions of any length) to ms.
fn parse_time(s: &str) -> Option<i64> {
    let s = s.trim();
    let (hms, frac) = match s.find(['.', ',']) {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (s, ""),
    };
    let mut total = 0i64;
    for part in hms.split(':') {
        total = total * 60 + part.trim().parse::<i64>().ok()?;
    }
    let ms = if frac.is_empty() {
        0
    } else {
        let digits: String = frac.chars().take_while(|c| c.is_ascii_digit()).take(3).collect();
        let n: i64 = digits.parse().ok()?;
        n * 10i64.pow(3 - digits.len() as u32)
    };
    Some(total * 1000 + ms)
}

fn fmt_time(ms: i64, sep: char, hours_pad: bool) -> String {
    let ms = ms.max(0);
    let h = ms / 3_600_000;
    let m = ms / 60_000 % 60;
    let s = ms / 1000 % 60;
    if hours_pad {
        format!("{h:02}:{m:02}:{s:02}{sep}{:03}", ms % 1000)
    } else {
        format!("{h}:{m:02}:{s:02}{sep}{:03}", ms % 1000)
    }
}

// ───────────── SRT / VTT / SBV ─────────────

fn parse_blocks(text: &str, fmt: &str) -> Vec<Cue> {
    let mut cues = Vec::new();
    for block in text.trim_start_matches('\u{feff}').split("\n\n") {
        let lines: Vec<&str> = block.lines().collect();
        let (times, rest): (Option<(i64, i64)>, &[&str]) = if fmt == "sbv" {
            match lines.iter().position(|l| l.contains(',') && l.contains(':') && l.matches(':').count() >= 4) {
                Some(i) => {
                    let (a, b) = lines[i].split_once(',').unwrap_or(("", ""));
                    (parse_time(a).zip(parse_time(b)), &lines[i + 1..])
                }
                None => (None, &[][..]),
            }
        } else {
            match lines.iter().position(|l| l.contains("-->")) {
                Some(i) => {
                    let (a, b) = lines[i].split_once("-->").unwrap_or(("", ""));
                    let b = b.trim().split([' ', '\t']).next().unwrap_or("");
                    (parse_time(a).zip(parse_time(b)), &lines[i + 1..])
                }
                None => (None, &[][..]),
            }
        };
        if let Some((start, end)) = times {
            let text = strip_markup(&rest.join("\n")).trim().to_string();
            cues.push(Cue { start, end, text });
        }
    }
    cues
}

fn write_srt(cues: &[Cue]) -> String {
    let mut s = String::new();
    for (i, c) in cues.iter().enumerate() {
        s.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            fmt_time(c.start, ',', true),
            fmt_time(c.end, ',', true),
            c.text
        ));
    }
    s
}

fn write_vtt(cues: &[Cue]) -> String {
    let mut s = String::from("WEBVTT\n\n");
    for c in cues {
        s.push_str(&format!(
            "{} --> {}\n{}\n\n",
            fmt_time(c.start, '.', true),
            fmt_time(c.end, '.', true),
            c.text.replace("-->", "->")
        ));
    }
    s
}

fn write_sbv(cues: &[Cue]) -> String {
    let mut s = String::new();
    for c in cues {
        s.push_str(&format!("{},{}\n{}\n\n", fmt_time(c.start, '.', false), fmt_time(c.end, '.', false), c.text));
    }
    s
}

// ───────────── ASS / SSA ─────────────

fn ass_time(s: &str) -> Option<i64> {
    parse_time(s)
}

fn parse_ass(text: &str) -> Vec<Cue> {
    let mut cues = Vec::new();
    let mut in_events = false;
    let (mut i_start, mut i_end, mut i_text, mut n_fields) = (1usize, 2usize, 9usize, 10usize);
    for line in text.trim_start_matches('\u{feff}').lines() {
        let l = line.trim();
        if l.starts_with('[') && l.ends_with(']') {
            in_events = l.eq_ignore_ascii_case("[events]");
            continue;
        }
        if !in_events {
            continue;
        }
        if let Some(f) = l.strip_prefix("Format:") {
            let cols: Vec<String> = f.split(',').map(|c| c.trim().to_ascii_lowercase()).collect();
            n_fields = cols.len();
            i_start = cols.iter().position(|c| c == "start").unwrap_or(1);
            i_end = cols.iter().position(|c| c == "end").unwrap_or(2);
            i_text = cols.iter().position(|c| c == "text").unwrap_or(n_fields - 1);
        } else if let Some(d) = l.strip_prefix("Dialogue:") {
            let parts: Vec<&str> = d.trim_start().splitn(n_fields, ',').collect();
            if parts.len() <= i_text.max(i_start).max(i_end) {
                continue;
            }
            if let (Some(start), Some(end)) = (ass_time(parts[i_start]), ass_time(parts[i_end])) {
                let t = parts[i_text].replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " ");
                cues.push(Cue { start, end, text: strip_markup(&t).trim().to_string() });
            }
        }
    }
    cues
}

fn write_ass(cues: &[Cue], ass: bool) -> String {
    let t = |ms: i64| {
        let ms = ms.max(0);
        format!("{}:{:02}:{:02}.{:02}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000 / 10)
    };
    let mut s = String::new();
    if ass {
        s.push_str("[Script Info]\nScriptType: v4.00+\nWrapStyle: 0\nPlayResX: 1280\nPlayResY: 720\n\n");
        s.push_str("[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");
        s.push_str("Style: Default,Arial,48,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,2,1,2,10,10,30,1\n\n");
        s.push_str("[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");
    } else {
        s.push_str("[Script Info]\nScriptType: v4.00\n\n");
        s.push_str("[V4 Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, TertiaryColour, BackColour, Bold, Italic, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, AlphaLevel, Encoding\n");
        s.push_str("Style: Default,Arial,48,16777215,255,0,0,0,0,1,2,1,2,10,10,30,0,1\n\n");
        s.push_str("[Events]\nFormat: Marked, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");
    }
    for c in cues {
        let layer = if ass { "Dialogue: 0" } else { "Dialogue: Marked=0" };
        s.push_str(&format!("{layer},{},{},Default,,0,0,0,,{}\n", t(c.start), t(c.end), c.text.replace('\n', "\\N")));
    }
    s
}

// ───────────── MicroDVD ─────────────

fn parse_microdvd(text: &str, fps: f64) -> Vec<Cue> {
    let mut cues = Vec::new();
    let mut fps = fps;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let l = line.trim();
        let Some(rest) = l.strip_prefix('{') else { continue };
        let Some((a, rest)) = rest.split_once('}') else { continue };
        let Some(rest) = rest.strip_prefix('{') else { continue };
        let Some((b, body)) = rest.split_once('}') else { continue };
        let (Ok(a), Ok(b)) = (a.trim().parse::<i64>(), b.trim().parse::<i64>()) else { continue };
        if cues.is_empty() && a == 1 && b == 1 {
            if let Ok(f) = body.trim().parse::<f64>() {
                if f > 0.0 {
                    fps = f;
                    continue;
                }
            }
        }
        let ms = |f: i64| (f as f64 * 1000.0 / fps).round() as i64;
        cues.push(Cue { start: ms(a), end: ms(b), text: strip_markup(&body.replace('|', "\n")).trim().to_string() });
    }
    cues
}

// ───────────── LRC ─────────────

fn parse_lrc(text: &str) -> Vec<Cue> {
    let mut raw: Vec<(i64, String)> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let mut rest = line.trim();
        let mut times = Vec::new();
        while let Some(r) = rest.strip_prefix('[') {
            let Some((tag, after)) = r.split_once(']') else { break };
            match parse_time(tag) {
                Some(t) if tag.contains(':') && tag.chars().next().is_some_and(|c| c.is_ascii_digit()) => times.push(t),
                _ => break,
            }
            rest = after;
        }
        for t in times {
            raw.push((t, rest.trim().to_string()));
        }
    }
    raw.sort_by_key(|r| r.0);
    let mut cues = Vec::new();
    for i in 0..raw.len() {
        let end = raw.get(i + 1).map_or(raw[i].0 + 3000, |n| n.0);
        cues.push(Cue { start: raw[i].0, end, text: raw[i].1.clone() });
    }
    cues
}

// ───────────── TTML ─────────────

fn ttml_time(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Some(v) = s.strip_suffix("ms") {
        return v.parse::<f64>().ok().map(|x| x.round() as i64);
    }
    if let Some(v) = s.strip_suffix('s') {
        return v.parse::<f64>().ok().map(|x| (x * 1000.0).round() as i64);
    }
    if s.matches(':').count() == 3 {
        // hh:mm:ss:frames – assume 25 fps
        let (hms, f) = s.rsplit_once(':')?;
        return Some(parse_time(hms)? + f.parse::<i64>().ok()? * 40);
    }
    parse_time(s)
}

fn parse_ttml(text: &str) -> Result<Vec<Cue>> {
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_str(text);
    let mut cues = Vec::new();
    let mut cur: Option<(i64, i64, String)> = None;
    loop {
        match r.read_event().map_err(err)? {
            Event::Start(e) if e.local_name().as_ref() == "p" => {
                let (mut b, mut en, mut dur) = (None, None, None);
                for a in e.attributes().flatten() {
                    let v = a.normalized_value(quick_xml::XmlVersion::Implicit1_0).map_err(err)?;
                    match a.key.local_name().as_ref() {
                        "begin" => b = ttml_time(&v),
                        "end" => en = ttml_time(&v),
                        "dur" => dur = ttml_time(&v),
                        _ => {}
                    }
                }
                let b = b.unwrap_or(0);
                cur = Some((b, en.or(dur.map(|d| b + d)).unwrap_or(b + 3000), String::new()));
            }
            Event::Empty(e) if e.local_name().as_ref() == "br" => {
                if let Some(c) = cur.as_mut() {
                    c.2.push('\n');
                }
            }
            Event::Text(t) => {
                if let Some(c) = cur.as_mut() {
                    c.2.push_str(&t.xml_content(quick_xml::XmlVersion::Implicit1_0));
                }
            }
            Event::GeneralRef(g) => {
                if let Some(c) = cur.as_mut() {
                    if let Ok(Some(ch)) = g.resolve_char_ref() {
                        c.2.push(ch);
                    } else if let Some(s) = quick_xml::escape::resolve_predefined_entity(&g) {
                        c.2.push_str(s);
                    }
                }
            }
            Event::End(e) if e.local_name().as_ref() == "p" => {
                if let Some((start, end, t)) = cur.take() {
                    let lines: Vec<String> =
                        t.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
                    cues.push(Cue { start, end, text: lines.join("\n").trim().to_string() });
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(cues)
}

fn write_ttml(cues: &[Cue]) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<tt xmlns=\"http://www.w3.org/ns/ttml\" xml:lang=\"en\">\n  <body>\n    <div>\n",
    );
    for c in cues {
        let body = escape_html(&c.text).replace('\n', "<br/>");
        s.push_str(&format!(
            "      <p begin=\"{}\" end=\"{}\">{}</p>\n",
            fmt_time(c.start, '.', true),
            fmt_time(c.end, '.', true),
            body
        ));
    }
    s.push_str("    </div>\n  </body>\n</tt>\n");
    s
}

// ───────────── SAMI ─────────────

fn parse_smi(text: &str) -> Vec<Cue> {
    let lower = text.to_ascii_lowercase();
    let mut syncs: Vec<(i64, String)> = Vec::new();
    let mut pos = 0;
    while let Some(i) = lower[pos..].find("<sync") {
        let start = pos + i;
        let Some(tag_end) = lower[start..].find('>') else { break };
        let tag = &lower[start..start + tag_end];
        let body_start = start + tag_end + 1;
        let body_end = lower[body_start..].find("<sync").map_or(text.len(), |j| body_start + j);
        let ms = tag.find("start").and_then(|k| {
            let v: String =
                tag[k..].chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
            v.parse::<i64>().ok()
        });
        if let Some(ms) = ms {
            let body = text[body_start..body_end]
                .replace("<br>", "\n")
                .replace("<BR>", "\n")
                .replace("<br/>", "\n")
                .replace("<Br>", "\n");
            let t = strip_markup(&body);
            let t: Vec<String> = t.lines().map(|l| l.trim().to_string()).collect();
            syncs.push((ms, t.join("\n").trim().to_string()));
        }
        pos = body_end;
    }
    let mut cues = Vec::new();
    for i in 0..syncs.len() {
        if syncs[i].1.trim().is_empty() {
            continue;
        }
        let end = syncs.get(i + 1).map_or(syncs[i].0 + 3000, |n| n.0);
        cues.push(Cue { start: syncs[i].0, end, text: syncs[i].1.clone() });
    }
    cues
}

fn write_smi(cues: &[Cue]) -> String {
    let mut s = String::from(
        "<SAMI>\n<HEAD>\n<TITLE>Subtitles</TITLE>\n<STYLE TYPE=\"text/css\">\n<!--\nP { font-family: Arial; font-size: 20pt; text-align: center; }\n.ENCC { Name: English; lang: en-US; }\n-->\n</STYLE>\n</HEAD>\n<BODY>\n",
    );
    for c in cues {
        s.push_str(&format!("<SYNC Start={}><P Class=ENCC>{}\n", c.start, escape_html(&c.text).replace('\n', "<br>")));
        s.push_str(&format!("<SYNC Start={}><P Class=ENCC>&nbsp;\n", c.end));
    }
    s.push_str("</BODY>\n</SAMI>\n");
    s
}
