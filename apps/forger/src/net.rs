//! Playing together. One game decides, the others send wishes and show what
//! it tells them. `protocol`, `server` and `client` only handle bytes, `link`
//! and `lan` are the way to the network.

/// Browsers let no page call other computers directly, so the menu does not
/// offer it there.
pub const POSSIBLE: bool = !cfg!(target_family = "wasm");

#[path = "net/client.rs"]
pub mod client;
#[path = "net/protocol.rs"]
pub mod protocol;
#[path = "net/server.rs"]
pub mod server;
#[cfg(any(target_os = "none", feature = "native"))]
#[path = "net/alone.rs"]
pub mod alone;
#[cfg(any(target_os = "none", feature = "native"))]
#[path = "net/lan.rs"]
pub mod lan;
#[cfg(any(target_os = "none", feature = "native"))]
#[path = "net/link.rs"]
pub mod link;
