// SPDX-License-Identifier: MIT
#![no_std]
#![deny(unsafe_code)]

#[cfg(feature = "station")]
pub use wpa_core;

pub mod iwl_firmware;
mod security;
pub use security::{select_station, AmbiguousProfile, Beacon, WifiSecurity};

/// Channels a client may join: 2.4 GHz and the 5 GHz channels without radar
/// detection. The current regulatory profile decides on top of this.
pub fn client_channel(channel: u8) -> bool {
    matches!(channel, 1..=13 | 36 | 40 | 44 | 48 | 149 | 153 | 157 | 161 | 165)
}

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
