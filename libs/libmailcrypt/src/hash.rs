// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Hash algorithms, HMAC and PBKDF2 on top of the libtls primitives.

use alloc::vec::Vec;
use libtls::crypto::{sha1, sha256, sha384, sha512};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hash {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl Hash {
    pub fn len(self) -> usize {
        match self {
            Hash::Sha1 => 20,
            Hash::Sha256 => 32,
            Hash::Sha384 => 48,
            Hash::Sha512 => 64,
        }
    }

    pub fn block_len(self) -> usize {
        match self {
            Hash::Sha1 | Hash::Sha256 => 64,
            _ => 128,
        }
    }

    pub fn digest(self, data: &[u8]) -> Vec<u8> {
        match self {
            Hash::Sha1 => sha1::sha1(data).to_vec(),
            Hash::Sha256 => sha256::sha256(data).to_vec(),
            Hash::Sha384 => sha384::sha384(data).to_vec(),
            Hash::Sha512 => sha512::sha512(data).to_vec(),
        }
    }

    /// DER `AlgorithmIdentifier` value of the hash OID (without NULL).
    pub fn oid(self) -> &'static [u8] {
        match self {
            Hash::Sha1 => &[0x2b, 0x0e, 0x03, 0x02, 0x1a],
            Hash::Sha256 => &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01],
            Hash::Sha384 => &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02],
            Hash::Sha512 => &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03],
        }
    }

    pub fn from_oid(oid: &[u8]) -> Option<Hash> {
        [Hash::Sha1, Hash::Sha256, Hash::Sha384, Hash::Sha512].into_iter().find(|h| h.oid() == oid)
    }

    /// OpenPGP hash algorithm number (RFC 4880 9.4).
    pub fn pgp_id(self) -> u8 {
        match self {
            Hash::Sha1 => 2,
            Hash::Sha256 => 8,
            Hash::Sha384 => 9,
            Hash::Sha512 => 10,
        }
    }

    pub fn from_pgp_id(id: u8) -> Option<Hash> {
        match id {
            2 => Some(Hash::Sha1),
            8 => Some(Hash::Sha256),
            9 => Some(Hash::Sha384),
            10 => Some(Hash::Sha512),
            _ => None,
        }
    }
}

pub fn hmac(h: Hash, key: &[u8], data: &[u8]) -> Vec<u8> {
    let bl = h.block_len();
    let mut k = if key.len() > bl { h.digest(key) } else { key.to_vec() };
    k.resize(bl, 0);
    let mut inner: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    inner.extend_from_slice(data);
    let ih = h.digest(&inner);
    let mut outer: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    outer.extend_from_slice(&ih);
    h.digest(&outer)
}

pub fn pbkdf2(h: Hash, password: &[u8], salt: &[u8], iterations: u32, dk_len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(dk_len);
    let mut block = 1u32;
    while out.len() < dk_len {
        let mut s = salt.to_vec();
        s.extend_from_slice(&block.to_be_bytes());
        let mut u = hmac(h, password, &s);
        let mut t = u.clone();
        for _ in 1..iterations {
            u = hmac(h, password, &u);
            for (a, b) in t.iter_mut().zip(&u) {
                *a ^= b;
            }
        }
        out.extend_from_slice(&t);
        block += 1;
    }
    out.truncate(dk_len);
    out
}
