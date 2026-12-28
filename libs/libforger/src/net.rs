//! Playing together. One game decides, the others send wishes and show what
//! it tells them. `protocol`, `server` and `client` only handle bytes. The way
//! to the network belongs to the program.

#[path = "net/access.rs"]
pub mod access;
#[path = "net/client.rs"]
pub mod client;
#[path = "net/commands.rs"]
pub mod commands;
#[path = "net/hosting.rs"]
pub mod hosting;
#[path = "net/naming.rs"]
pub mod naming;
#[path = "net/orders.rs"]
pub mod orders;
#[path = "net/protocol.rs"]
pub mod protocol;
#[path = "net/retry.rs"]
pub mod retry;
#[path = "net/rules.rs"]
pub mod rules;
#[path = "net/server.rs"]
pub mod server;
#[path = "net/telling.rs"]
pub mod telling;
