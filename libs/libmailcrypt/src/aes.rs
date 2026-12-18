// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! AES (FIPS 197) with CBC, CFB (OpenPGP) and key wrap (RFC 3394).
//!
//! libtls only has the encrypt direction; CBC decryption needs the inverse.
//! Table based, not constant time: keys live in a desktop process, the code
//! is not used for network-facing handshakes.

use alloc::vec::Vec;

const fn xtime(x: u8) -> u8 {
    (x << 1) ^ if x & 0x80 != 0 { 0x1b } else { 0 }
}

const fn gmul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0;
    while b != 0 {
        if b & 1 != 0 {
            p ^= a;
        }
        a = xtime(a);
        b >>= 1;
    }
    p
}

const fn gen_sbox() -> ([u8; 256], [u8; 256]) {
    let mut s = [0u8; 256];
    let mut inv = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        // multiplicative inverse: x^254
        let mut x = 0u8;
        if i != 0 {
            let b = i as u8;
            let mut r = 1u8;
            let mut sq = b;
            let mut e = 254u32;
            while e != 0 {
                if e & 1 != 0 {
                    r = gmul(r, sq);
                }
                sq = gmul(sq, sq);
                e >>= 1;
            }
            x = r;
        }
        let mut y = x;
        y ^= x.rotate_left(1) ^ x.rotate_left(2) ^ x.rotate_left(3) ^ x.rotate_left(4) ^ 0x63;
        s[i] = y;
        inv[y as usize] = i as u8;
        i += 1;
    }
    (s, inv)
}

const SBOXES: ([u8; 256], [u8; 256]) = gen_sbox();

pub struct Aes {
    rk: [[u8; 16]; 15],
    rounds: usize,
}

impl Aes {
    /// Key of 16, 24 or 32 bytes.
    pub fn new(key: &[u8]) -> Option<Aes> {
        let nk = match key.len() {
            16 => 4,
            24 => 6,
            32 => 8,
            _ => return None,
        };
        let rounds = nk + 6;
        let total = 4 * (rounds + 1);
        let mut w: Vec<[u8; 4]> = Vec::with_capacity(total);
        for i in 0..nk {
            w.push([key[4 * i], key[4 * i + 1], key[4 * i + 2], key[4 * i + 3]]);
        }
        let mut rcon = 1u8;
        for i in nk..total {
            let mut t = w[i - 1];
            if i % nk == 0 {
                t = [SBOXES.0[t[1] as usize] ^ rcon, SBOXES.0[t[2] as usize], SBOXES.0[t[3] as usize], SBOXES.0[t[0] as usize]];
                rcon = xtime(rcon);
            } else if nk > 6 && i % nk == 4 {
                t = [SBOXES.0[t[0] as usize], SBOXES.0[t[1] as usize], SBOXES.0[t[2] as usize], SBOXES.0[t[3] as usize]];
            }
            let p = w[i - nk];
            w.push([p[0] ^ t[0], p[1] ^ t[1], p[2] ^ t[2], p[3] ^ t[3]]);
        }
        let mut rk = [[0u8; 16]; 15];
        for r in 0..=rounds {
            for c in 0..4 {
                rk[r][4 * c..4 * c + 4].copy_from_slice(&w[4 * r + c]);
            }
        }
        Some(Aes { rk, rounds })
    }

    fn add_key(s: &mut [u8; 16], k: &[u8; 16]) {
        for i in 0..16 {
            s[i] ^= k[i];
        }
    }

    pub fn encrypt_block(&self, b: &mut [u8; 16]) {
        Self::add_key(b, &self.rk[0]);
        for r in 1..=self.rounds {
            for x in b.iter_mut() {
                *x = SBOXES.0[*x as usize];
            }
            // ShiftRows (state is column-major: index = 4*col + row)
            let t = *b;
            for c in 0..4 {
                for row in 0..4 {
                    b[4 * c + row] = t[4 * ((c + row) % 4) + row];
                }
            }
            if r != self.rounds {
                for c in 0..4 {
                    let col = [b[4 * c], b[4 * c + 1], b[4 * c + 2], b[4 * c + 3]];
                    let all = col[0] ^ col[1] ^ col[2] ^ col[3];
                    for row in 0..4 {
                        b[4 * c + row] = col[row] ^ all ^ xtime(col[row] ^ col[(row + 1) % 4]);
                    }
                }
            }
            Self::add_key(b, &self.rk[r]);
        }
    }

    pub fn decrypt_block(&self, b: &mut [u8; 16]) {
        Self::add_key(b, &self.rk[self.rounds]);
        for r in (0..self.rounds).rev() {
            // InvShiftRows
            let t = *b;
            for c in 0..4 {
                for row in 0..4 {
                    b[4 * ((c + row) % 4) + row] = t[4 * c + row];
                }
            }
            for x in b.iter_mut() {
                *x = SBOXES.1[*x as usize];
            }
            Self::add_key(b, &self.rk[r]);
            if r != 0 {
                for c in 0..4 {
                    let col = [b[4 * c], b[4 * c + 1], b[4 * c + 2], b[4 * c + 3]];
                    for row in 0..4 {
                        b[4 * c + row] = gmul(col[row], 14)
                            ^ gmul(col[(row + 1) % 4], 11)
                            ^ gmul(col[(row + 2) % 4], 13)
                            ^ gmul(col[(row + 3) % 4], 9);
                    }
                }
            }
        }
    }
}

/// CBC with PKCS#7 padding.
pub fn cbc_encrypt(key: &[u8], iv: &[u8; 16], data: &[u8]) -> Option<Vec<u8>> {
    let aes = Aes::new(key)?;
    let pad = 16 - data.len() % 16;
    let mut buf = data.to_vec();
    buf.extend(core::iter::repeat(pad as u8).take(pad));
    let mut prev = *iv;
    for chunk in buf.chunks_mut(16) {
        let mut b = [0u8; 16];
        for i in 0..16 {
            b[i] = chunk[i] ^ prev[i];
        }
        aes.encrypt_block(&mut b);
        chunk.copy_from_slice(&b);
        prev = b;
    }
    Some(buf)
}

pub fn cbc_decrypt(key: &[u8], iv: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    if iv.len() != 16 || data.is_empty() || data.len() % 16 != 0 {
        return None;
    }
    let aes = Aes::new(key)?;
    let mut prev = [0u8; 16];
    prev.copy_from_slice(iv);
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(16) {
        let mut b = [0u8; 16];
        b.copy_from_slice(chunk);
        let c = b;
        aes.decrypt_block(&mut b);
        for i in 0..16 {
            b[i] ^= prev[i];
        }
        prev = c;
        out.extend_from_slice(&b);
    }
    let pad = *out.last()? as usize;
    if pad == 0 || pad > 16 || pad > out.len() || out[out.len() - pad..].iter().any(|b| *b as usize != pad) {
        return None;
    }
    out.truncate(out.len() - pad);
    Some(out)
}

/// Full-block CFB as used by OpenPGP (no padding). `decrypt` selects the direction.
pub fn cfb(key: &[u8], iv: &[u8; 16], data: &[u8], decrypt: bool) -> Option<Vec<u8>> {
    let aes = Aes::new(key)?;
    let mut reg = *iv;
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(16) {
        let mut ks = reg;
        aes.encrypt_block(&mut ks);
        let mut next = [0u8; 16];
        for (i, b) in chunk.iter().enumerate() {
            let o = b ^ ks[i];
            out.push(o);
            next[i] = if decrypt { *b } else { o };
        }
        if chunk.len() == 16 {
            reg = next;
        }
    }
    Some(out)
}

/// AES key wrap (RFC 3394).
pub fn key_wrap(kek: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    if key.len() % 8 != 0 || key.len() < 16 {
        return None;
    }
    let aes = Aes::new(kek)?;
    let n = key.len() / 8;
    let mut a = [0xa6u8; 8];
    let mut r: Vec<[u8; 8]> = key.chunks(8).map(|c| c.try_into().unwrap()).collect();
    for j in 0..6 {
        for i in 0..n {
            let mut b = [0u8; 16];
            b[..8].copy_from_slice(&a);
            b[8..].copy_from_slice(&r[i]);
            aes.encrypt_block(&mut b);
            let t = (n * j + i + 1) as u64;
            for k in 0..8 {
                a[k] = b[k] ^ t.to_be_bytes()[k];
            }
            r[i].copy_from_slice(&b[8..]);
        }
    }
    let mut out = a.to_vec();
    for x in r {
        out.extend_from_slice(&x);
    }
    Some(out)
}

pub fn key_unwrap(kek: &[u8], wrapped: &[u8]) -> Option<Vec<u8>> {
    if wrapped.len() % 8 != 0 || wrapped.len() < 24 {
        return None;
    }
    let aes = Aes::new(kek)?;
    let n = wrapped.len() / 8 - 1;
    let mut a = [0u8; 8];
    a.copy_from_slice(&wrapped[..8]);
    let mut r: Vec<[u8; 8]> = wrapped[8..].chunks(8).map(|c| c.try_into().unwrap()).collect();
    for j in (0..6).rev() {
        for i in (0..n).rev() {
            let t = (n * j + i + 1) as u64;
            let mut b = [0u8; 16];
            for k in 0..8 {
                b[k] = a[k] ^ t.to_be_bytes()[k];
            }
            b[8..].copy_from_slice(&r[i]);
            aes.decrypt_block(&mut b);
            a.copy_from_slice(&b[..8]);
            r[i].copy_from_slice(&b[8..]);
        }
    }
    if a != [0xa6u8; 8] {
        return None;
    }
    let mut out = Vec::new();
    for x in r {
        out.extend_from_slice(&x);
    }
    Some(out)
}
