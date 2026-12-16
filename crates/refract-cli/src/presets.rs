//! Saved option presets (`<config dir>/presets.toml`).

use anyhow::{Context, Result};
use refract_core::Options;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(untagged)]
enum Scalar {
    #[default]
    None,
    B(bool),
    I(i64),
    F(f64),
    S(String),
}

impl Scalar {
    fn to_s(&self) -> String {
        match self {
            Scalar::None => String::new(),
            Scalar::B(b) => b.to_string(),
            Scalar::I(i) => i.to_string(),
            Scalar::F(f) => f.to_string(),
            Scalar::S(s) => s.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct RawPreset {
    /// `convert` (default when absent) or `compress`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    to: Option<String>,
    /// Compress presets: strength 0..=100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    level: Option<u8>,
    #[serde(default)]
    options: BTreeMap<String, Scalar>,
}

#[derive(Debug, Clone, Default)]
pub struct Preset {
    pub kind: PresetKind,
    pub to: Option<String>,
    /// Compress presets: strength 0..=100.
    pub level: Option<u8>,
    pub options: Options,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PresetKind {
    #[default]
    Convert,
    Compress,
}

impl PresetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PresetKind::Convert => "convert",
            PresetKind::Compress => "compress",
        }
    }
    fn parse(s: Option<&str>) -> Self {
        if s.is_some_and(|k| k.eq_ignore_ascii_case("compress")) { Self::Compress } else { Self::Convert }
    }
}

/// Directory holding `presets.toml`. `REFRACT_CONFIG_DIR` overrides (tests, portable installs).
pub fn config_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("REFRACT_CONFIG_DIR") {
        return Some(PathBuf::from(d));
    }
    directories::ProjectDirs::from("dev", "refract", "refract").map(|d| d.config_dir().to_path_buf())
}

pub fn presets_path() -> Result<PathBuf> {
    Ok(config_dir().context("cannot determine the config directory")?.join("presets.toml"))
}

pub fn load() -> Result<BTreeMap<String, Preset>> {
    let path = presets_path()?;
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    let raw: BTreeMap<String, RawPreset> =
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    Ok(raw
        .into_iter()
        .map(|(k, p)| {
            let mut o = Options::new();
            for (key, v) in p.options {
                o.set(key, v.to_s());
            }
            (k, Preset { kind: PresetKind::parse(p.kind.as_deref()), to: p.to, level: p.level, options: o })
        })
        .collect())
}

pub fn save_all(presets: &BTreeMap<String, Preset>) -> Result<()> {
    let path = presets_path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let raw: BTreeMap<String, RawPreset> = presets
        .iter()
        .map(|(k, p)| {
            let options = p.options.0.iter().map(|(a, b)| (a.clone(), Scalar::S(b.clone()))).collect();
            let kind = (p.kind == PresetKind::Compress).then(|| p.kind.as_str().to_string());
            (k.clone(), RawPreset { kind, to: p.to.clone(), level: p.level, options })
        })
        .collect();
    std::fs::write(&path, toml::to_string_pretty(&raw)?).with_context(|| format!("writing {}", path.display()))
}

/// The preset `name`, which must be of `kind`.
pub fn get_kind(name: &str, kind: PresetKind) -> Result<Preset> {
    let p = get(name)?;
    if p.kind != kind {
        anyhow::bail!("preset '{name}' is a {} preset; use it with `refract {}`", p.kind.as_str(), p.kind.as_str());
    }
    Ok(p)
}

pub fn get(name: &str) -> Result<Preset> {
    let all = load()?;
    all.get(name).cloned().with_context(|| {
        let names: Vec<_> = all.keys().cloned().collect();
        if names.is_empty() {
            format!("no preset named '{name}' (none saved yet; see `refract preset save --help`)")
        } else {
            format!("no preset named '{name}' (have: {})", names.join(", "))
        }
    })
}
