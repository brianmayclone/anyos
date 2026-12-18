// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! AES-OCB (RFC 7253) with a 128-bit tag, as used by GnuPG's AEAD packets.

use alloc::vec::Vec;

use crate::aes::Aes;

fn dbl(b: &[u8; 16]) -> [u8; 16] {
    let mut o = [0u8; 16];
    let carry = b[0] >> 7;
    for i in 0..15 {
        o[i] = (b[i] << 1) | (b[i + 1] >> 7);
    }
    o[15] = (b[15] << 1) ^ if carry != 0 { 0x87 } else { 0 };
    o
}

fn xor(a: &mut [u8; 16], b: &[u8]) {
    for i in 0..16.min(b.len()) {
        a[i] ^= b[i];
    }
}

struct Ocb {
    aes: Aes,
    l_star: [u8; 16],
    l_dollar: [u8; 16],
    l: Vec<[u8; 16]>,
}

impl Ocb {
    fn new(key: &[u8]) -> Option<Ocb> {
        let aes = Aes::new(key)?;
        let mut z = [0u8; 16];
        aes.encrypt_block(&mut z);
        let l_dollar = dbl(&z);
        let l0 = dbl(&l_dollar);
        Some(Ocb { aes, l_star: z, l_dollar, l: alloc::vec![l0] })
    }

    fn l(&mut self, i: usize) -> [u8; 16] {
        while self.l.len() <= i {
            let n = dbl(self.l.last().unwrap());
            self.l.push(n);
        }
        self.l[i]
    }

    fn init_offset(&self, nonce: &[u8]) -> [u8; 16] {
        let mut n = [0u8; 16];
        n[15 - nonce.len()] |= 1;
        n[16 - nonce.len()..].copy_from_slice(nonce);
        let bottom = (n[15] & 0x3f) as usize;
        n[15] &= 0xc0;
        let mut ktop = n;
        self.aes.encrypt_block(&mut ktop);
        let mut stretch = [0u8; 24];
        stretch[..16].copy_from_slice(&ktop);
        for i in 0..8 {
            stretch[16 + i] = ktop[i] ^ ktop[i + 1];
        }
        let mut off = [0u8; 16];
        let (byte, bit) = (bottom / 8, bottom % 8);
        for i in 0..16 {
            off[i] = if bit == 0 { stretch[byte + i] } else { (stretch[byte + i] << bit) | (stretch[byte + i + 1] >> (8 - bit)) };
        }
        off
    }

    fn hash(&mut self, a: &[u8]) -> [u8; 16] {
        let mut sum = [0u8; 16];
        let mut off = [0u8; 16];
        let full = a.len() / 16;
        for i in 0..full {
            let l = self.l((i + 1).trailing_zeros() as usize);
            xor(&mut off, &l);
            let mut b = [0u8; 16];
            b.copy_from_slice(&a[16 * i..16 * i + 16]);
            xor(&mut b, &off);
            self.aes.encrypt_block(&mut b);
            xor(&mut sum, &b);
        }
        let rem = &a[full * 16..];
        if !rem.is_empty() {
            let ls = self.l_star;
            xor(&mut off, &ls);
            let mut b = [0u8; 16];
            b[..rem.len()].copy_from_slice(rem);
            b[rem.len()] = 0x80;
            xor(&mut b, &off);
            self.aes.encrypt_block(&mut b);
            xor(&mut sum, &b);
        }
        sum
    }
}

/// Decrypt `ct` (ciphertext followed by a 16 byte tag). `None` if the tag fails.
pub fn decrypt(key: &[u8], nonce: &[u8], aad: &[u8], ct: &[u8]) -> Option<Vec<u8>> {
    if ct.len() < 16 || nonce.is_empty() || nonce.len() > 15 {
        return None;
    }
    let (body, tag) = ct.split_at(ct.len() - 16);
    let mut o = Ocb::new(key)?;
    let mut off = o.init_offset(nonce);
    let mut checksum = [0u8; 16];
    let mut out = Vec::with_capacity(body.len());
    let full = body.len() / 16;
    for i in 0..full {
        let l = o.l((i + 1).trailing_zeros() as usize);
        xor(&mut off, &l);
        let mut b = [0u8; 16];
        b.copy_from_slice(&body[16 * i..16 * i + 16]);
        xor(&mut b, &off);
        o.aes.decrypt_block(&mut b);
        xor(&mut b, &off);
        xor(&mut checksum, &b);
        out.extend_from_slice(&b);
    }
    let rem = &body[full * 16..];
    if !rem.is_empty() {
        let ls = o.l_star;
        xor(&mut off, &ls);
        let mut pad = off;
        o.aes.encrypt_block(&mut pad);
        let mut last = [0u8; 16];
        for i in 0..rem.len() {
            last[i] = rem[i] ^ pad[i];
        }
        out.extend_from_slice(&last[..rem.len()]);
        last[rem.len()] = 0x80;
        for x in last[rem.len() + 1..].iter_mut() {
            *x = 0;
        }
        xor(&mut checksum, &last);
    }
    let ld = o.l_dollar;
    xor(&mut checksum, &off);
    xor(&mut checksum, &ld);
    o.aes.encrypt_block(&mut checksum);
    let h = o.hash(aad);
    xor(&mut checksum, &h);
    // constant time compare
    let diff = checksum.iter().zip(tag).fold(0u8, |a, (x, y)| a | (x ^ y));
    if diff == 0 {
        Some(out)
    } else {
        None
    }
}

/// Encrypt; returns ciphertext followed by the tag.
pub fn encrypt(key: &[u8], nonce: &[u8], aad: &[u8], pt: &[u8]) -> Option<Vec<u8>> {
    let mut o = Ocb::new(key)?;
    let mut off = o.init_offset(nonce);
    let mut checksum = [0u8; 16];
    let mut out = Vec::with_capacity(pt.len() + 16);
    let full = pt.len() / 16;
    for i in 0..full {
        let l = o.l((i + 1).trailing_zeros() as usize);
        xor(&mut off, &l);
        let mut b = [0u8; 16];
        b.copy_from_slice(&pt[16 * i..16 * i + 16]);
        xor(&mut checksum, &b);
        xor(&mut b, &off);
        o.aes.encrypt_block(&mut b);
        xor(&mut b, &off);
        out.extend_from_slice(&b);
    }
    let rem = &pt[full * 16..];
    if !rem.is_empty() {
        let ls = o.l_star;
        xor(&mut off, &ls);
        let mut pad = off;
        o.aes.encrypt_block(&mut pad);
        for i in 0..rem.len() {
            out.push(rem[i] ^ pad[i]);
        }
        let mut last = [0u8; 16];
        last[..rem.len()].copy_from_slice(rem);
        last[rem.len()] = 0x80;
        xor(&mut checksum, &last);
    }
    let ld = o.l_dollar;
    xor(&mut checksum, &off);
    xor(&mut checksum, &ld);
    o.aes.encrypt_block(&mut checksum);
    let h = o.hash(aad);
    xor(&mut checksum, &h);
    out.extend_from_slice(&checksum);
    Some(out)
}
