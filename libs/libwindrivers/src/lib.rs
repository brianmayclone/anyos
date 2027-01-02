//! What every program needs that looks for Windows drivers: the pages of the
//! Microsoft Update Catalog (`catalog`) and the check of a signature list
//! (`Digests`).
//!
//! Nothing here touches the network, files or devices, so it also builds for
//! Windows, macOS and Linux. `libdevices`, `libprep` and System Update use it.
//! Each of them decides itself which package it takes.
#![no_std]
extern crate alloc;

pub mod attempts;
pub mod package;
pub mod catalog;
pub mod wifi_trial;

use libinf::signature::Crypto;
use libtls::crypto::{bignum::BigUint, rsa, sha1, sha256};

/// The functions of `libtls` for `libinf::signature::Catalog`
pub struct Digests;
impl Crypto for Digests {
    fn sha1(data: &[u8]) -> [u8; 20] {
        sha1::sha1(data)
    }
    fn sha256(data: &[u8]) -> [u8; 32] {
        sha256::sha256(data)
    }
    fn rsa(modulus: &[u8], exponent: &[u8], signature: &[u8], hash: &[u8; 32]) -> bool {
        let key = rsa::RsaPublicKey {
            n: BigUint::from_be_bytes(modulus),
            e: BigUint::from_be_bytes(exponent),
        };
        rsa::verify_pkcs1_v15(&key, signature, hash, rsa::HashAlgorithm::Sha256)
    }
}
