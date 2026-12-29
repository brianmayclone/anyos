// SPDX-License-Identifier: MIT
//! Messages between a program that shows web pages and the service that draws
//! them. Only the format: whoever uses it sends, receives and decides.
//!
//! The other side is never trusted. A message that is too long or ends early
//! is an error, and an unknown kind is left to the caller, who skips it.
//! `include/webwire.h` holds the same numbers for C.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod broker;
mod fields;
mod frame;
mod messages;
#[cfg(test)]
mod tests;

pub use fields::Broken;
pub use frame::{Frame, Frames, ANSWER, HEADER, LONGEST};
pub use messages::*;

/// Both sides say this in their first message.
pub const VERSION: u32 = 1;
