//! Playing together: what the core knows of it, and in `wire` the way to the
//! network.

pub use libforger::net::*;

/// Browsers let no page call other computers directly, so the menu does not
/// offer it there.
pub const POSSIBLE: bool = !cfg!(target_family = "wasm");

#[path = "net/wire.rs"]
mod wire;
pub use wire::*;
