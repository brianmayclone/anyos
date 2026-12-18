// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! RSA: PKCS#1 v1.5 signatures and encryption, key parsing.

use alloc::vec::Vec;
use libtls::crypto::bignum::BigUint;

use crate::asn1;
use crate::hash::Hash;
use crate::{Error, RandomFn};

#[derive(Clone)]
pub struct RsaPublic {
    pub n: BigUint,
    pub e: BigUint,
}

#[derive(Clone)]
pub struct RsaPrivate {
    pub public: RsaPublic,
    pub d: BigUint,
    pub p: BigUint,
    pub q: BigUint,
    pub dp: BigUint,
    pub dq: BigUint,
    pub qinv: BigUint,
}

impl RsaPublic {
    pub fn from_be(n: &[u8], e: &[u8]) -> RsaPublic {
        RsaPublic { n: BigUint::from_be_bytes(n), e: BigUint::from_be_bytes(e) }
    }

    pub fn size(&self) -> usize {
        (self.n.bit_len() + 7) / 8
    }

    fn public_op(&self, data: &[u8]) -> Option<Vec<u8>> {
        let c = BigUint::from_be_bytes(data);
        if c.cmp(&self.n) >= 0 {
            return None;
        }
        Some(c.powmod(&self.e, &self.n).to_be_bytes_padded(self.size()))
    }

    /// `RSAPublicKey ::= SEQUENCE { n, e }`
    pub fn from_pkcs1(der: &[u8]) -> Option<RsaPublic> {
        let s = asn1::parse(der)?;
        let c = s.children();
        if c.len() < 2 {
            return None;
        }
        Some(RsaPublic::from_be(c[0].value, c[1].value))
    }

    pub fn to_pkcs1(&self) -> Vec<u8> {
        asn1::seq(&[&asn1::integer_u(&self.n.to_be_bytes()), &asn1::integer_u(&self.e.to_be_bytes())])
    }

    /// EMSA-PKCS1-v1_5 verification (compares the whole encoded message).
    pub fn verify(&self, hash: Hash, digest: &[u8], sig: &[u8]) -> bool {
        let k = self.size();
        if sig.len() > k || k < 11 + digest.len() {
            return false;
        }
        let Some(em) = self.public_op(sig) else { return false };
        match emsa_encode(hash, digest, k) {
            Some(expect) => em == expect,
            None => false,
        }
    }

    /// RSAES-PKCS1-v1_5 encryption.
    pub fn encrypt(&self, msg: &[u8], rng: RandomFn) -> Result<Vec<u8>, Error> {
        let k = self.size();
        if msg.len() + 11 > k {
            return Err(Error::Format("message too long for RSA key"));
        }
        let mut em = alloc::vec![0u8; k];
        em[1] = 2;
        let ps = k - msg.len() - 3;
        let mut tmp = [0u8; 1];
        for i in 0..ps {
            loop {
                rng(&mut tmp);
                if tmp[0] != 0 {
                    break;
                }
            }
            em[2 + i] = tmp[0];
        }
        em[2 + ps] = 0;
        em[3 + ps..].copy_from_slice(msg);
        self.public_op(&em).ok_or(Error::Format("RSA encrypt"))
    }
}

fn emsa_encode(hash: Hash, digest: &[u8], k: usize) -> Option<Vec<u8>> {
    let alg = asn1::seq(&[&asn1::tlv(asn1::OID, hash.oid()), &asn1::null()]);
    let di = asn1::seq(&[&alg, &asn1::octets(digest)]);
    if k < di.len() + 11 {
        return None;
    }
    let mut em = alloc::vec![0xffu8; k];
    em[0] = 0;
    em[1] = 1;
    let sep = k - di.len() - 1;
    em[sep] = 0;
    em[sep + 1..].copy_from_slice(&di);
    Some(em)
}

impl RsaPrivate {
    /// Private-key operation with the Chinese remainder theorem.
    fn private_op(&self, data: &[u8]) -> Option<Vec<u8>> {
        let k = self.public.size();
        let c = BigUint::from_be_bytes(data);
        if c.cmp(&self.public.n) >= 0 {
            return None;
        }
        let m1 = c.rem(&self.p).powmod(&self.dp, &self.p);
        let m2 = c.rem(&self.q).powmod(&self.dq, &self.q);
        // h = qinv * (m1 - m2) mod p
        let diff = m1.add(&self.p).sub(&m2.rem(&self.p)).rem(&self.p);
        let h = self.qinv.mulmod(&diff, &self.p);
        let m = m2.add(&h.mul(&self.q));
        // Fault check: m^e must give back c.
        if m.powmod(&self.public.e, &self.public.n).cmp(&c) != 0 {
            return None;
        }
        Some(m.to_be_bytes_padded(k))
    }

    pub fn sign(&self, hash: Hash, digest: &[u8]) -> Result<Vec<u8>, Error> {
        let em = emsa_encode(hash, digest, self.public.size()).ok_or(Error::Format("RSA key too small"))?;
        self.private_op(&em).ok_or(Error::Format("RSA sign"))
    }

    /// RSAES-PKCS1-v1_5 decryption. Errors do not say where the padding broke.
    pub fn decrypt(&self, ct: &[u8]) -> Result<Vec<u8>, Error> {
        let em = self.private_op(ct).ok_or(Error::BadSignature)?;
        if em.len() < 11 || em[0] != 0 || em[1] != 2 {
            return Err(Error::BadSignature);
        }
        let sep = em[2..].iter().position(|b| *b == 0).ok_or(Error::BadSignature)? + 2;
        if sep < 10 {
            return Err(Error::BadSignature);
        }
        Ok(em[sep + 1..].to_vec())
    }

    /// `RSAPrivateKey` (PKCS#1).
    pub fn from_pkcs1(der: &[u8]) -> Option<RsaPrivate> {
        let s = asn1::parse(der)?;
        let c = s.children();
        if c.len() < 9 {
            return None;
        }
        let g = |i: usize| BigUint::from_be_bytes(c[i].value);
        Some(RsaPrivate {
            public: RsaPublic { n: g(1), e: g(2) },
            d: g(3),
            p: g(4),
            q: g(5),
            dp: g(6),
            dq: g(7),
            qinv: g(8),
        })
    }

    pub fn to_pkcs1(&self) -> Vec<u8> {
        let i = |b: &BigUint| asn1::integer_u(&b.to_be_bytes());
        asn1::seq(&[
            &asn1::integer_small(0),
            &i(&self.public.n),
            &i(&self.public.e),
            &i(&self.d),
            &i(&self.p),
            &i(&self.q),
            &i(&self.dp),
            &i(&self.dq),
            &i(&self.qinv),
        ])
    }
}
