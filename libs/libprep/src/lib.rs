//! What *anyOS Install-Preparation* does, apart from the window, the network
//! and the files. The programs for anyOS and for other systems share it.
#![cfg_attr(not(feature = "host"), no_std)]
extern crate alloc;

pub mod chips;
pub mod drivers;
pub mod graphics;
pub mod iso;
pub mod release;
pub mod stick;
#[cfg(feature = "system")]
pub mod system;

use alloc::{string::String, vec::Vec};

/// Access to the network. Every call may end early because the user cancels.
pub trait Net {
    type Error;
    fn text(&self, url: &str, form: Option<&str>) -> Result<String, Self::Error>;
    /// Load a file of at most `limit` bytes.
    fn bytes(&self, url: &str, limit: usize, progress: &mut dyn FnMut(u64, u64)) -> Result<Vec<u8>, Self::Error>;
    /// Address after all redirections, size, and date of the last change
    fn look(&self, url: &str) -> Result<(String, u64, String), Self::Error>;
    fn wait(&self, seconds: u64) -> Result<(), Self::Error>;
    /// The answer makes no sense.
    fn odd(what: &str) -> Self::Error;
    /// The content differs from its published checksum.
    fn damaged() -> Self::Error;
}
