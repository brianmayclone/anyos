//! Pages in a window. This crate knows no kind of document.
#![cfg_attr(not(any(test, feature = "host")), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod contract;
pub mod layout;
pub mod pixels;
#[cfg(feature = "window")]
mod pane;

pub use contract::*;
pub use layout::{Layout, Place, Zoom};
#[cfg(feature = "window")]
pub use pane::Pane;
