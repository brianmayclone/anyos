//! Messages between programs, the Dock and the compositor that go beyond the
//! protocol of windows: icons and starts for the Dock, previews of windows.
//!
//! Sender and receiver use the same module, so that both agree about the
//! layout of the shared memory. Nothing is drawn here, and a receiver never
//! trusts what the sender wrote. Used by the Dock, the compositor, the session
//! host, the App Store and the layers for foreign programs.
#![no_std]
extern crate alloc;

pub mod dock_icon;
pub mod program_start;
pub mod window_previews;
