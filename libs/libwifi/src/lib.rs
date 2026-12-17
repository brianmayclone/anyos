// SPDX-License-Identifier: MIT
#![no_std]
#![deny(unsafe_code)]

#[cfg(feature = "station")]
pub use wpa_core;

pub mod iwl_firmware;
mod security;
pub use security::{Beacon, WifiSecurity};

/// Number of entries in the kernel's bounded scan cache.
pub const SCAN_LIMIT: usize = 128;
pub const SCAN_ENTRY: usize = 48;

#[cfg(feature = "station")]
extern crate alloc;
#[cfg(feature = "station")]
pub mod eap;
#[cfg(feature = "station")]
pub mod selftest;
#[cfg(feature = "station")]
pub mod station;
#[cfg(feature = "bearssl")]
#[allow(unsafe_code)]
pub mod tls;
