//! Playing together. One game decides, the others send wishes and show what
//! it tells them. `protocol`, `server` and `client` only handle bytes, `link`
//! and `lan` are the way to the network.

#[path = "net/client.rs"]
pub mod client;
#[path = "net/protocol.rs"]
pub mod protocol;
#[path = "net/server.rs"]
pub mod server;
#[cfg(target_os = "none")]
#[path = "net/alone.rs"]
pub mod alone;
#[cfg(target_os = "none")]
#[path = "net/lan.rs"]
pub mod lan;
#[cfg(target_os = "none")]
#[path = "net/link.rs"]
pub mod link;
