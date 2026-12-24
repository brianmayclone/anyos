// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! libmailcrypt: OpenPGP and S/MIME (CMS) for anyMail.
//!
//! Pure Rust on top of the libtls primitives (big numbers, SHA-2, X25519, Ed25519).
//! Private keys are handled as opaque blobs: the caller keeps them in
//! `keyringd` and hands them in only for the moment of use.

#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod aes;
pub mod asn1;
pub mod cms;
pub mod codec;
pub use libtls::crypto::ed25519;
pub mod hash;
pub mod inflate;
pub mod keys;
pub mod mime;
pub mod ocb;
pub mod pgp;
pub mod pgp_key;
pub mod rsa;
pub mod x509;

/// Source of random bytes supplied by the application.
pub type RandomFn = fn(&mut [u8]);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Malformed input.
    Format(&'static str),
    /// Feature or algorithm not implemented.
    Unsupported(&'static str),
    /// The passphrase is wrong.
    BadPassphrase,
    /// Needed key or certificate is missing.
    NoKey,
    /// Signature or integrity check failed.
    BadSignature,
}
