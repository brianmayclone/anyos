//! Playing together. One game decides, the others send wishes and show what
//! it tells them. `protocol`, `server` and `client` only handle bytes, `wire`
//! has the way to the network.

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
// Tests of the rules alone go without connections.
#[cfg(any(target_os = "none", feature = "native"))]
#[path = "net/wire.rs"]
mod wire;
#[cfg(any(target_os = "none", feature = "native"))]
pub use wire::*;
