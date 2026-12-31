//! Pages in a window. This crate knows no kind of document.
//!
//! A document fulfils [`Paged`]. The program owns it and a [`PageView`], and
//! gives both to a [`Host`], which connects mouse, keys and thumbnails.
#![cfg_attr(not(any(test, feature = "host")), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod contract;
pub mod layout;
pub mod pixels;
#[cfg(feature = "window")]
mod events;
#[cfg(feature = "window")]
mod field;
pub mod marks;
#[cfg(feature = "window")]
mod pane;
pub mod pictures;
#[cfg(feature = "window")]
mod thumbs;
#[cfg(feature = "window")]
mod view;

pub use contract::*;
pub use layout::{Layout, Place, Zoom};
#[cfg(feature = "window")]
pub use {events::Host, pane::Pane, thumbs::Thumbs, view::{News, PageView}};
