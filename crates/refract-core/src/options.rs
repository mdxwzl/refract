//! Declarative conversion options.
//!
//! A backend describes its options once as [`OptionSpec`]s. The CLI parses
//! `-o key=value` against them and the GUI renders controls from them, so a
//! new backend gets both for free.

use serde::Serialize;
use std::collections::BTreeMap;

use crate::{Error, Result};

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum OptionKind {
    Int {
        min: i64,
        max: i64,
        default: i64,
    },
    Float {
        min: f64,
        max: f64,
        default: f64,
    },
    Bool {
        default: bool,
    },
    /// One of a fixed set. `values` are (value, label).
    Choice {
        values: Vec<(String, String)>,
        default: String,
    },
    /// Free text, e.g. "192k", "1920x1080", "1-3,5".
    Text {
        default: String,
        placeholder: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct OptionSpec {
    /// kebab-case key, used as `-o key=value`.
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: OptionKind,
    /// Advanced options are collapsed in the GUI by default.
    pub advanced: bool,
}

impl OptionSpec {
    pub fn int(key: &'static str, label: &'static str, min: i64, max: i64, default: i64) -> Self {
        Self { key, label, help: "", kind: OptionKind::Int { min, max, default }, advanced: false }
    }
    pub fn float(key: &'static str, label: &'static str, min: f64, max: f64, default: f64) -> Self {
        Self { key, label, help: "", kind: OptionKind::Float { min, max, default }, advanced: false }
    }
    pub fn bool(key: &'static str, label: &'static str, default: bool) -> Self {
        Self { key, label, help: "", kind: OptionKind::Bool { default }, advanced: false }
    }
    pub fn choice(key: &'static str, label: &'static str, values: &[(&str, &str)], default: &str) -> Self {
        Self {
            key,
            label,
            help: "",
            kind: OptionKind::Choice {
                values: values.iter().map(|(v, l)| (v.to_string(), l.to_string())).collect(),
                default: default.to_string(),
            },
            advanced: false,
        }
    }
    pub fn text(key: &'static str, label: &'static str, default: &str, placeholder: &str) -> Self {
        Self {
            key,
            label,
            help: "",
            kind: OptionKind::Text { default: default.into(), placeholder: placeholder.into() },
            advanced: false,
        }
    }
    pub fn help(mut self, help: &'static str) -> Self {
        self.help = help;
        self
    }
    pub fn advanced(mut self) -> Self {
        self.advanced = true;
        self
    }

    /// Validate a raw string value against this spec.
    pub fn validate(&self, raw: &str) -> Result<()> {
        let bad = |m: String| Error::InvalidOption { key: self.key.into(), message: m };
        match &self.kind {
            OptionKind::Int { min, max, .. } => {
                let v: i64 = raw.parse().map_err(|_| bad(format!("'{raw}' is not an integer")))?;
                if v < *min || v > *max {
                    return Err(bad(format!("{v} is outside {min}..={max}")));
                }
            }
            OptionKind::Float { min, max, .. } => {
                let v: f64 = raw.parse().map_err(|_| bad(format!("'{raw}' is not a number")))?;
                if v < *min || v > *max {
                    return Err(bad(format!("{v} is outside {min}..={max}")));
                }
            }
            OptionKind::Bool { .. } => {
                parse_bool(raw).ok_or_else(|| bad(format!("'{raw}' is not true/false")))?;
            }
            OptionKind::Choice { values, .. } => {
                if !values.iter().any(|(v, _)| v.eq_ignore_ascii_case(raw)) {
                    let allowed: Vec<_> = values.iter().map(|(v, _)| v.as_str()).collect();
                    return Err(bad(format!("'{raw}' is not one of {}", allowed.join(", "))));
                }
            }
            OptionKind::Text { .. } => {}
        }
        Ok(())
    }
}

fn parse_bool(raw: &str) -> Option<bool> {
    match raw.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" | "y" => Some(true),
        "0" | "false" | "no" | "off" | "n" => Some(false),
        _ => None,
    }
}

/// User-supplied option values (string-typed; parsed on access).
/// Backends should always fall back to their spec defaults when a key is absent.
#[derive(Debug, Clone, Default, Serialize, serde::Deserialize)]
pub struct Options(pub BTreeMap<String, String>);

impl Options {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set(&mut self, key: impl Into<String>, value: impl Into<String>) -> &mut Self {
        self.0.insert(key.into(), value.into());
        self
    }
    pub fn with(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.set(key, value);
        self
    }
    /// Parse `key=value` (as given on the command line).
    pub fn parse_kv(&mut self, kv: &str) -> Result<()> {
        let (k, v) = kv
            .split_once('=')
            .ok_or_else(|| Error::InvalidOption { key: kv.into(), message: "expected key=value".into() })?;
        self.set(k.trim(), v.trim());
        Ok(())
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn str(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(|s| s.as_str())
    }
    pub fn str_or<'a>(&'a self, key: &str, default: &'a str) -> &'a str {
        self.str(key).unwrap_or(default)
    }
    pub fn i64(&self, key: &str) -> Option<i64> {
        self.str(key).and_then(|s| s.parse().ok())
    }
    pub fn i64_or(&self, key: &str, default: i64) -> i64 {
        self.i64(key).unwrap_or(default)
    }
    pub fn f64(&self, key: &str) -> Option<f64> {
        self.str(key).and_then(|s| s.parse().ok())
    }
    pub fn f64_or(&self, key: &str, default: f64) -> f64 {
        self.f64(key).unwrap_or(default)
    }
    pub fn bool(&self, key: &str) -> Option<bool> {
        self.str(key).and_then(parse_bool)
    }
    pub fn bool_or(&self, key: &str, default: bool) -> bool {
        self.bool(key).unwrap_or(default)
    }
    /// Merge `other` on top of `self` (other wins).
    pub fn merged(&self, other: &Options) -> Options {
        let mut m = self.clone();
        for (k, v) in &other.0 {
            m.0.insert(k.clone(), v.clone());
        }
        m
    }
}
