//! Tool installation bridge.

/// Install a tool by key (e.g. `ffmpeg`). Returns a human-readable message.
pub fn install_tool(key: &str) -> refract_core::Result<String> {
    refract_external::install::install_tool(key)
}
