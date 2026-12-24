//! SSH 2 (RFC 4251 to 4254) without I/O of its own: the caller moves the
//! bytes between [`Client`] and the connection, so the same code runs in
//! programs, apps and host tests.
//!
//! Only current methods: X25519 key exchange, ChaCha20-Poly1305 or
//! AES-256-GCM, host keys Ed25519, ECDSA P-256 and RSA with SHA-2.

#![cfg_attr(not(test), no_std)]
extern crate alloc;

mod cipher;
mod client;
pub mod keys;
pub mod known_hosts;
pub mod sftp;
#[cfg(feature = "terminal")]
pub mod copy;
#[cfg(feature = "terminal")]
pub mod terminal;
mod transport;
pub mod wire;

pub use client::{Client, Event, Prompt};

use alloc::string::String;

/// Fills the buffer with random bytes, `false` if there are none.
pub type Random = fn(&mut [u8]) -> bool;

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// The other side broke the protocol.
    Protocol(&'static str),
    /// Both sides have no method in common for this.
    NoCommon(&'static str),
    /// The host key does not match its signature, or it changed.
    HostKey,
    /// A packet was changed on the way.
    Integrity,
    /// The system has no random numbers.
    Random,
    /// The other side ended the connection.
    Disconnected(String),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        match self {
            Error::Protocol(what) => write!(f, "the server broke the protocol: {what}"),
            Error::NoCommon(what) => write!(f, "the server supports none of the known methods: {what}"),
            Error::HostKey => write!(f, "the server could not prove its identity"),
            Error::Integrity => write!(f, "data was damaged on the way"),
            Error::Random => write!(f, "no random numbers available"),
            Error::Disconnected(why) => write!(f, "the server ended the connection: {why}"),
        }
    }
}

/// Overwrites a secret that is no longer needed.
pub(crate) fn wipe(secret: &mut [u8]) {
    for byte in secret {
        unsafe { core::ptr::write_volatile(byte, 0) };
    }
}
