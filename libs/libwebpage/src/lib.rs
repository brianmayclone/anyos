// SPDX-License-Identifier: MIT
//! Web pages for programs that do not draw them themselves: what a connection
//! asks for, done with libwebview. Sockets, shared memory and the clock belong
//! to the program that uses this, so all of it runs in tests on any computer
//! (`tests/browser/web_page.rs`).
//!
//! Still missing: loading remote documents, text fields, dialogs and other
//! scales than one pixel per point.
#![cfg_attr(not(feature = "host"), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

mod connection;
mod exchange;
mod page;
mod picture;

pub use connection::Connection;
pub use exchange::exchange;
pub use libwebview::js::{ScriptRequest, ScriptResponse};

/// One HTTP hop. The launcher checks permission on every call.
pub type Broker = fn(&ScriptRequest) -> Option<ScriptResponse>;
pub use picture::{bytes, Canvas};
