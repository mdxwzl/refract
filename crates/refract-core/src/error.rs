use std::path::PathBuf;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unknown format '{0}'")]
    UnknownFormat(String),

    #[error("could not detect the format of '{}'", .0.display())]
    UndetectedFormat(PathBuf),

    #[error("no conversion route from {from} to {to}")]
    NoRoute { from: String, to: String },

    #[error("{from} → {to} needs {tool}, which is not installed. {hint}")]
    ToolMissing { from: String, to: String, tool: String, hint: String },

    #[error("{tool} failed: {message}")]
    Tool { tool: String, message: String },

    #[error("invalid option '{key}': {message}")]
    InvalidOption { key: String, message: String },

    #[error("output '{}' already exists (use overwrite to replace it)", .0.display())]
    OutputExists(PathBuf),

    #[error("conversion cancelled")]
    Cancelled,

    #[error("{0}")]
    Unsupported(String),

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}

impl Error {
    /// Convenience for backends wrapping any foreign error.
    pub fn other(e: impl std::fmt::Display) -> Self {
        Self::Other(e.to_string())
    }

    pub fn tool(tool: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Tool { tool: tool.into(), message: message.into() }
    }

    /// Stable machine-readable error code (CLI exit codes, JSON output, GUI).
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownFormat(_) => "unknown_format",
            Self::UndetectedFormat(_) => "undetected_format",
            Self::NoRoute { .. } => "no_route",
            Self::ToolMissing { .. } => "tool_missing",
            Self::Tool { .. } => "tool_failed",
            Self::InvalidOption { .. } => "invalid_option",
            Self::OutputExists(_) => "output_exists",
            Self::Cancelled => "cancelled",
            Self::Unsupported(_) => "unsupported",
            Self::Io(_) => "io",
            Self::Other(_) => "other",
        }
    }
}
