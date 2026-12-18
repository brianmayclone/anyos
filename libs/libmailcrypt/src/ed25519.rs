// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Ed25519 (RFC 8032) on the libtls big number type.
//!
//! Slow compared with a dedicated field implementation (a signature takes a
//! few milliseconds on a desktop CPU), which is fine for mail. Not constant
//! time: keys are used on the user's own machine.

use alloc::vec::Vec;
use libtls::crypto::bignum::BigUint;
use libtls::crypto::sha512::sha512;

struct Ctx {
    p: BigUint,
    d: BigUint,
    l: BigUint,
    sqrt_m1: BigUint,
}

#[derive(Clone)]
struct Pt {
    x: BigUint,
    y: BigUint,
    z: BigUint,
    t: BigUint,
}

fn from_le(b: &[u8]) -> BigUint {
    let mut v = b.to_vec();
    v.reverse();
    BigUint::from_be_bytes(&v)
}

fn to_le(n: &BigUint, len: usize) -> Vec<u8> {
    let mut v = n.to_be_bytes_padded(len);
    v.reverse();
    v
}

impl Ctx {
    fn new() -> Ctx {
        let mut pb = alloc::vec![0xffu8; 32];
        pb[0] = 0x7f;
        pb[31] = 0xed;
        let p = BigUint::from_be_bytes(&pb);
        let two = BigUint::from_u64(2);
        let mut c = Ctx { p: p.clone(), d: BigUint::zero(), l: BigUint::zero(), sqrt_m1: BigUint::zero() };
        // d = -121665 / 121666
        let num = c.sub(&BigUint::zero(), &BigUint::from_u64(121665));
        c.d = c.mul(&num, &c.inv(&BigUint::from_u64(121666)));
        // sqrt(-1) = 2^((p-1)/4)
        let e = p.sub(&BigUint::one()).to_be_bytes();
        let _ = e;
        let exp = shr(&p.sub(&BigUint::one()), 2);
        c.sqrt_m1 = two.powmod(&exp, &p);
        // L = 2^252 + 27742317777372353535851937790883648493
        let l_low = BigUint::from_be_bytes(&[
            0x14, 0xde, 0xf9, 0xde, 0xa2, 0xf7, 0x9c, 0xd6, 0x58, 0x12, 0x63, 0x1a, 0x5c, 0xf5, 0xd3, 0xed,
        ]);
        let mut top = alloc::vec![0u8; 32];
        top[0] = 0x10;
        c.l = BigUint::from_be_bytes(&top).add(&l_low);
        c
    }

    fn mul(&self, a: &BigUint, b: &BigUint) -> BigUint {
        a.mulmod(b, &self.p)
    }

    fn add(&self, a: &BigUint, b: &BigUint) -> BigUint {
        a.add(b).rem(&self.p)
    }

    fn sub(&self, a: &BigUint, b: &BigUint) -> BigUint {
        a.add(&self.p).sub(&b.rem(&self.p)).rem(&self.p)
    }

    fn inv(&self, a: &BigUint) -> BigUint {
        a.powmod(&self.p.sub(&BigUint::from_u64(2)), &self.p)
    }

    fn identity(&self) -> Pt {
        Pt { x: BigUint::zero(), y: BigUint::one(), z: BigUint::one(), t: BigUint::zero() }
    }

    fn padd(&self, a: &Pt, b: &Pt) -> Pt {
        // Extended coordinates, a = -1 (RFC 8032 5.1.4).
        let two = BigUint::from_u64(2);
        let aa = self.mul(&self.sub(&a.y, &a.x), &self.sub(&b.y, &b.x));
        let bb = self.mul(&self.add(&a.y, &a.x), &self.add(&b.y, &b.x));
        let cc = self.mul(&self.mul(&a.t, &self.mul(&two, &self.d)), &b.t);
        let dd = self.mul(&self.mul(&a.z, &two), &b.z);
        let e = self.sub(&bb, &aa);
        let f = self.sub(&dd, &cc);
        let g = self.add(&dd, &cc);
        let h = self.add(&bb, &aa);
        Pt { x: self.mul(&e, &f), y: self.mul(&g, &h), t: self.mul(&e, &h), z: self.mul(&f, &g) }
    }

    fn mulscalar(&self, k: &BigUint, p: &Pt) -> Pt {
        let mut r = self.identity();
        let mut q = p.clone();
        for i in 0..k.bit_len() {
            if k.bit(i) != 0 {
                r = self.padd(&r, &q);
            }
            q = self.padd(&q, &q);
        }
        r
    }

    fn encode(&self, p: &Pt) -> [u8; 32] {
        let zi = self.inv(&p.z);
        let x = self.mul(&p.x, &zi);
        let y = self.mul(&p.y, &zi);
        let mut out = [0u8; 32];
        out.copy_from_slice(&to_le(&y, 32));
        if x.bit(0) != 0 {
            out[31] |= 0x80;
        }
        out
    }

    fn decode(&self, s: &[u8]) -> Option<Pt> {
        if s.len() != 32 {
            return None;
        }
        let sign = s[31] >> 7;
        let mut yb = s.to_vec();
        yb[31] &= 0x7f;
        let y = from_le(&yb);
        if y.cmp(&self.p) >= 0 {
            return None;
        }
        let one = BigUint::one();
        let y2 = self.mul(&y, &y);
        let u = self.sub(&y2, &one);
        let v = self.add(&self.mul(&self.d, &y2), &one);
        // x = u v^3 (u v^7)^((p-5)/8)
        let v3 = self.mul(&self.mul(&v, &v), &v);
        let v7 = self.mul(&self.mul(&v3, &v3), &v);
        let exp = shr(&self.p.sub(&BigUint::from_u64(5)), 3);
        let mut x = self.mul(&self.mul(&u, &v3), &self.mul(&u, &v7).powmod(&exp, &self.p));
        let vx2 = self.mul(&v, &self.mul(&x, &x));
        if vx2.cmp(&u) != 0 {
            if vx2.cmp(&self.sub(&BigUint::zero(), &u)) == 0 {
                x = self.mul(&x, &self.sqrt_m1);
            } else {
                return None;
            }
        }
        if x.is_zero() && sign == 1 {
            return None;
        }
        if (x.bit(0) as u8) != sign {
            x = self.sub(&BigUint::zero(), &x);
        }
        let t = self.mul(&x, &y);
        Some(Pt { x, y, z: one, t })
    }

    fn base(&self) -> Pt {
        let mut b = [0x66u8; 32];
        b[0] = 0x58;
        self.decode(&b).unwrap()
    }
}

fn shr(n: &BigUint, bits: usize) -> BigUint {
    // Divide by 2^bits through byte arithmetic.
    let be = n.to_be_bytes();
    let mut bytes = alloc::vec![0u8; be.len()];
    let mut carry = 0u8;
    for (i, b) in be.iter().enumerate() {
        bytes[i] = (b >> bits) | carry;
        carry = b << (8 - bits);
    }
    BigUint::from_be_bytes(&bytes)
}

fn scalar_from_hash(c: &Ctx, h: &[u8]) -> BigUint {
    from_le(h).rem(&c.l)
}

/// Public key of a 32-byte seed.
pub fn public_key(seed: &[u8; 32]) -> [u8; 32] {
    let c = Ctx::new();
    let (a, _) = expand(seed);
    c.encode(&c.mulscalar(&a, &c.base()))
}

fn expand(seed: &[u8; 32]) -> (BigUint, [u8; 32]) {
    let h = sha512(seed);
    let mut a = [0u8; 32];
    a.copy_from_slice(&h[..32]);
    a[0] &= 248;
    a[31] &= 127;
    a[31] |= 64;
    let mut prefix = [0u8; 32];
    prefix.copy_from_slice(&h[32..]);
    (from_le(&a), prefix)
}

pub fn sign(seed: &[u8; 32], msg: &[u8]) -> [u8; 64] {
    let c = Ctx::new();
    let (a, prefix) = expand(seed);
    let base = c.base();
    let pubk = c.encode(&c.mulscalar(&a, &base));
    let mut m = prefix.to_vec();
    m.extend_from_slice(msg);
    let r = scalar_from_hash(&c, &sha512(&m));
    let rp = c.encode(&c.mulscalar(&r, &base));
    let mut m = rp.to_vec();
    m.extend_from_slice(&pubk);
    m.extend_from_slice(msg);
    let k = scalar_from_hash(&c, &sha512(&m));
    let s = r.add(&k.mulmod(&a, &c.l)).rem(&c.l);
    let mut out = [0u8; 64];
    out[..32].copy_from_slice(&rp);
    out[32..].copy_from_slice(&to_le(&s, 32));
    out
}

pub fn verify(public: &[u8; 32], msg: &[u8], sig: &[u8]) -> bool {
    if sig.len() != 64 {
        return false;
    }
    let c = Ctx::new();
    let Some(a) = c.decode(public) else { return false };
    let Some(r) = c.decode(&sig[..32]) else { return false };
    let s = from_le(&sig[32..]);
    if s.cmp(&c.l) >= 0 {
        return false;
    }
    let mut m = sig[..32].to_vec();
    m.extend_from_slice(public);
    m.extend_from_slice(msg);
    let k = scalar_from_hash(&c, &sha512(&m));
    let lhs = c.mulscalar(&s, &c.base());
    let rhs = c.padd(&r, &c.mulscalar(&k, &a));
    c.encode(&lhs) == c.encode(&rhs)
}
