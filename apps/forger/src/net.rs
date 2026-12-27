//! Playing together. One game decides, the others send wishes and show what
//! it tells them. `protocol`, `server` and `client` only handle bytes, `link`
//! and `lan` are the way to the network.

/// Browsers let no page call other computers directly, so the menu does not
/// offer it there.
pub const POSSIBLE: bool = !cfg!(target_family = "wasm");

#[path = "net/access.rs"]
pub mod access;
#[path = "net/naming.rs"]
pub mod naming;
#[path = "net/client.rs"]
pub mod client;
#[path = "net/retry.rs"]
pub mod retry;
#[path = "net/rules.rs"]
pub mod rules;
#[path = "net/hosting.rs"]
pub mod hosting;
#[path = "net/orders.rs"]
pub mod orders;
#[path = "net/protocol.rs"]
pub mod protocol;
#[path = "net/telling.rs"]
pub mod telling;
#[path = "net/server.rs"]
pub mod server;
#[cfg(any(target_os = "none", feature = "native"))]
#[path = "net/alone.rs"]
pub mod alone;
#[cfg(any(target_os = "none", feature = "native"))]
#[path = "net/gate.rs"]
pub mod gate;
#[cfg(any(target_os = "none", feature = "native"))]
#[path = "net/inbox.rs"]
pub mod inbox;
#[cfg(any(target_os = "none", feature = "native"))]
#[path = "net/keys.rs"]
pub mod keys;
#[cfg(any(target_os = "none", feature = "native"))]
#[path = "net/lan.rs"]
pub mod lan;
#[cfg(any(target_os = "none", feature = "native"))]
#[path = "net/link.rs"]
pub mod link;
#[cfg(any(target_os = "none", feature = "native"))]
#[path = "net/visit.rs"]
pub mod visit;
