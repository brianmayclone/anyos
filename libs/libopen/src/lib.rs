//! Opens files the way a double click does. The Finder, the desktop, the
//! search, Surf and the command `open` all use this, so that a file opens the
//! same way everywhere. Programs of other systems go to their layer: WXE for
//! Windows, MXE for macOS, LXE for Linux and AXE for Android.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod address;
pub mod content;
#[cfg(any(target_os = "none", test))]
pub mod disc_image;
pub mod launcher;
pub mod layer;
#[cfg(target_os = "none")]
pub mod registry;
#[cfg(target_os = "none")]
mod start;
pub mod types;
#[cfg(target_os = "none")]
pub mod web;
#[cfg(all(target_os = "none", feature = "ui"))]
pub mod ui;

#[cfg(target_os = "none")]
pub use start::{open, open_as, open_with, start_program, Opened};
