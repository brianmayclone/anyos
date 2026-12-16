//! Typed event system — closure registry + event definitions.
//!
//! Events are organized into:
//! - `shared/` — event types used by multiple controls (ClickEvent, ValueChangedEvent, etc.)
//! - Control-specific files — events unique to a single control (ColorSelectedEvent, etc.)

mod registry;
pub(crate) use registry::register;
mod color;
pub mod shared;

// Re-export all event types at the events:: level
pub use color::ColorSelectedEvent;
pub use shared::*;
