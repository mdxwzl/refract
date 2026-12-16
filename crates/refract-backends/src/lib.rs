//! One-stop constructor for an [`Engine`] with every backend registered.
//!
//! Order matters only for tie-breaking; native backends come first.

use refract_core::{BackendRef, Engine};

pub fn all() -> Vec<BackendRef> {
    let mut v = Vec::new();
    v.extend(refract_native_media::backends());
    v.extend(refract_native_data::backends());
    v.extend(refract_external::backends());
    v
}

pub fn engine() -> Engine {
    Engine::new(all())
}
