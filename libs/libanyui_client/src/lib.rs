//! libanyui_client — UI widget library.
//!
//! On anyOS: loads libanyui.so via dl_open and provides typed control wrappers.
//! On host: provides stub implementations for surf-host testing.

#![cfg_attr(not(feature = "host"), no_std)]

extern crate alloc;

#[allow(dead_code)]
use libdesktop::title_actions;
pub use title_actions::TitleAction;
pub use anyos_std::dock;

// Keep native layouts, input conversion and device-pixel canvases on the
// same rounding rules as the renderer, including at fractional scales.
pub use libpixel::dpi;

mod deferred_tab;
pub use deferred_tab::DeferredTab;

mod mark;
pub use mark::Mark;

// ── Host mode: stub implementations ─────────────────────────────────────────
#[cfg(feature = "host")]
mod host;
#[cfg(feature = "host")]
pub use host::*;

// ── anyOS mode: full DLL-backed implementation ──────────────────────────────
#[cfg(not(feature = "host"))]
mod events;
#[cfg(not(feature = "host"))]
pub use events::*;

#[cfg(not(feature = "host"))]
pub mod icon;
#[cfg(not(feature = "host"))]
pub use icon::{Icon, IconType};

#[cfg(not(feature = "host"))]
pub mod theme;

#[cfg(not(feature = "host"))]
pub mod admin;
#[cfg(not(feature = "host"))]
pub mod bars;
#[cfg(not(feature = "host"))]
pub mod form;
#[cfg(not(feature = "host"))]
pub mod inspector;
#[cfg(not(feature = "host"))]
pub mod steps;

#[cfg(not(feature = "host"))]
use dynlink::{dl_open, dl_sym, DlHandle};

// The remaining ~1200 lines of anyOS implementation (constants, DLL binding,
// Control/Container structs, all widget types, etc.) are in anyos_rest.rs.
// include!() pastes them here verbatim, so all paths (mod controls, etc.) work.
#[cfg(not(feature = "host"))]
include!("anyos_rest.rs");
