// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! OpenPGP packets and keys (RFC 4880 / RFC 6637): packet framing, public
//! and secret key parsing, fingerprints, S2K.

use alloc::string::String;
use alloc::vec::Vec;
use libtls::crypto::bignum::BigUint;

use crate::aes;
use crate::hash::Hash;
use crate::rsa::{RsaPrivate, RsaPublic};
use crate::Error;

pub const OID_ED25519: [u8; 9] = [0x2b, 0x06, 0x01, 0x04, 0x01, 0xda, 0x47, 0x0f, 0x01];
pub const OID_CV25519: [u8; 10] = [0x2b, 0x06, 0x01, 0x04, 0x01, 0x97, 0x55, 0x01, 0x05, 0x01];
pub const OID_P256: [u8; 8] = [0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];

pub struct Packet {
    pub tag: u8,
    pub body: Vec<u8>,
}

/// Split a binary OpenPGP stream into packets (old and new format, partial
/// lengths joined).
pub fn read_packets(mut d: &[u8]) -> Result<Vec<Packet>, Error> {
    let mut out = Vec::new();
    while !d.is_empty() {
        let b = d[0];
        if b & 0x80 == 0 {
            return Err(Error::Format("OpenPGP: not a packet"));
        }
        let (tag, mut rest);
        let mut body = Vec::new();
        if b & 0x40 != 0 {
            tag = b & 0x3f;
            rest = &d[1..];
            loop {
                let l0 = *rest.first().ok_or(Error::Format("OpenPGP: truncated"))? as usize;
                let (len, hdr, partial) = if l0 < 192 {
                    (l0, 1, false)
                } else if l0 < 224 {
                    (((l0 - 192) << 8) + *rest.get(1).ok_or(Error::Format("OpenPGP: truncated"))? as usize + 192, 2, false)
                } else if l0 == 255 {
                    let v = rest.get(1..5).ok_or(Error::Format("OpenPGP: truncated"))?;
                    (u32::from_be_bytes([v[0], v[1], v[2], v[3]]) as usize, 5, false)
                } else {
                    (1usize << (l0 & 0x1f), 1, true)
                };
                let end = hdr + len;
                body.extend_from_slice(rest.get(hdr..end).ok_or(Error::Format("OpenPGP: truncated"))?);
                rest = &rest[end..];
                if !partial {
                    break;
                }
            }
        } else {
            tag = (b >> 2) & 0x0f;
            let (len, hdr) = match b & 3 {
                0 => (*d.get(1).ok_or(Error::Format("OpenPGP: truncated"))? as usize, 2),
                1 => (u16::from_be_bytes([*d.get(1).ok_or(Error::Format("OpenPGP: truncated"))?, *d.get(2).ok_or(Error::Format("OpenPGP: truncated"))?]) as usize, 3),
                2 => {
                    let v = d.get(1..5).ok_or(Error::Format("OpenPGP: truncated"))?;
                    (u32::from_be_bytes([v[0], v[1], v[2], v[3]]) as usize, 5)
                }
                _ => (d.len() - 1, 1),
            };
            body.extend_from_slice(d.get(hdr..hdr + len).ok_or(Error::Format("OpenPGP: truncated"))?);
            rest = &d[hdr + len..];
        }
        out.push(Packet { tag, body });
        d = rest;
    }
    Ok(out)
}

/// New-format packet.
pub fn packet(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut v = alloc::vec![0xc0 | tag];
    let n = body.len();
    if n < 192 {
        v.push(n as u8);
    } else if n < 8384 {
        v.push(((n - 192) >> 8) as u8 + 192);
        v.push((n - 192) as u8);
    } else {
        v.push(255);
        v.extend_from_slice(&(n as u32).to_be_bytes());
    }
    v.extend_from_slice(body);
    v
}

pub fn read_mpi<'a>(d: &mut &'a [u8]) -> Result<&'a [u8], Error> {
    if d.len() < 2 {
        return Err(Error::Format("OpenPGP: short MPI"));
    }
    let bits = u16::from_be_bytes([d[0], d[1]]) as usize;
    let n = (bits + 7) / 8;
    let v = d.get(2..2 + n).ok_or(Error::Format("OpenPGP: short MPI"))?;
    *d = &d[2 + n..];
    Ok(v)
}

pub fn mpi(bytes: &[u8]) -> Vec<u8> {
    let mut i = 0;
    while i < bytes.len() && bytes[i] == 0 {
        i += 1;
    }
    let b = &bytes[i..];
    let bits = if b.is_empty() { 0 } else { (b.len() - 1) * 8 + (8 - b[0].leading_zeros() as usize) };
    let mut v = alloc::vec![(bits >> 8) as u8, bits as u8];
    v.extend_from_slice(b);
    v
}

#[derive(Clone, Debug)]
pub enum Material {
    Rsa { n: Vec<u8>, e: Vec<u8> },
    Ed25519([u8; 32]),
    Cv25519 { point: [u8; 32], kdf_hash: u8, kdf_cipher: u8 },
    EcdsaP256(Vec<u8>),
    Other,
}

#[derive(Clone)]
pub struct PubKey {
    pub created: u32,
    pub algo: u8,
    pub material: Material,
    pub fpr: [u8; 20],
    /// Public key packet body (version .. material).
    pub body: Vec<u8>,
    /// Key flags of the binding signature (0x01 certify, 0x02 sign, 0x04/0x08 encrypt).
    pub flags: Option<u8>,
    /// Seconds after creation, 0 = never.
    pub expires: u32,
    pub revoked: bool,
}

impl PubKey {
    pub fn key_id(&self) -> [u8; 8] {
        let mut k = [0u8; 8];
        k.copy_from_slice(&self.fpr[12..]);
        k
    }

    pub fn can_encrypt(&self) -> bool {
        matches!(self.material, Material::Rsa { .. } | Material::Cv25519 { .. }) && self.flags.map_or(true, |f| f & 0x0c != 0)
    }

    pub fn can_sign(&self) -> bool {
        matches!(self.material, Material::Rsa { .. } | Material::Ed25519(_) | Material::EcdsaP256(_)) && self.flags.map_or(true, |f| f & 0x02 != 0)
    }

    pub fn usable(&self, now: u32) -> bool {
        !self.revoked && (self.expires == 0 || now == 0 || self.created.saturating_add(self.expires) > now)
    }

    pub fn rsa(&self) -> Option<RsaPublic> {
        match &self.material {
            Material::Rsa { n, e } => Some(RsaPublic::from_be(n, e)),
            _ => None,
        }
    }
}

/// Parse the public part of a key packet body; returns the key and the
/// number of bytes it occupies.
pub fn parse_public(body: &[u8]) -> Result<(PubKey, usize), Error> {
    if body.len() < 6 || body[0] != 4 {
        return Err(Error::Unsupported("OpenPGP key version (only v4)"));
    }
    let created = u32::from_be_bytes([body[1], body[2], body[3], body[4]]);
    let algo = body[5];
    let mut r = &body[6..];
    let material = match algo {
        1 | 2 | 3 => {
            let n = read_mpi(&mut r)?.to_vec();
            let e = read_mpi(&mut r)?.to_vec();
            Material::Rsa { n, e }
        }
        22 | 18 | 19 => {
            let ol = *r.first().ok_or(Error::Format("OpenPGP: curve"))? as usize;
            let oid = r.get(1..1 + ol).ok_or(Error::Format("OpenPGP: curve"))?;
            r = &r[1 + ol..];
            let pt = read_mpi(&mut r)?;
            match algo {
                22 if oid == OID_ED25519 && pt.len() == 33 && pt[0] == 0x40 => {
                    let mut k = [0u8; 32];
                    k.copy_from_slice(&pt[1..]);
                    Material::Ed25519(k)
                }
                18 => {
                    let kl = *r.first().ok_or(Error::Format("OpenPGP: KDF"))? as usize;
                    let kdf = r.get(1..1 + kl).ok_or(Error::Format("OpenPGP: KDF"))?;
                    r = &r[1 + kl..];
                    if oid == OID_CV25519 && pt.len() == 33 && pt[0] == 0x40 && kl == 3 {
                        let mut k = [0u8; 32];
                        k.copy_from_slice(&pt[1..]);
                        Material::Cv25519 { point: k, kdf_hash: kdf[1], kdf_cipher: kdf[2] }
                    } else {
                        Material::Other
                    }
                }
                19 if oid == OID_P256 && pt.len() == 65 => Material::EcdsaP256(pt.to_vec()),
                _ => Material::Other,
            }
        }
        _ => return Err(Error::Unsupported("OpenPGP public key algorithm")),
    };
    let used = body.len() - r.len();
    let pk = &body[..used];
    let mut h = alloc::vec![0x99u8, (used >> 8) as u8, used as u8];
    h.extend_from_slice(pk);
    let mut fpr = [0u8; 20];
    fpr.copy_from_slice(&Hash::Sha1.digest(&h));
    Ok((PubKey { created, algo, material, fpr, body: pk.to_vec(), flags: None, expires: 0, revoked: false }, used))
}

/// A transferable public key: primary key, user IDs, subkeys.
#[derive(Clone)]
pub struct Cert {
    pub primary: PubKey,
    pub uids: Vec<String>,
    pub subkeys: Vec<PubKey>,
    /// The packets as they were imported (for storage).
    pub raw: Vec<u8>,
}

impl Cert {
    pub fn fingerprint_hex(&self) -> String {
        crate::codec::hex(&self.primary.fpr)
    }

    pub fn all_keys(&self) -> impl Iterator<Item = &PubKey> {
        core::iter::once(&self.primary).chain(self.subkeys.iter())
    }

    pub fn has_email(&self, addr: &str) -> bool {
        let a = addr.to_ascii_lowercase();
        self.uids.iter().any(|u| {
            let l = u.to_ascii_lowercase();
            l.contains(&alloc::format!("<{}>", a)) || l == a
        })
    }

    /// Newest usable encryption key.
    pub fn encryption_key(&self, now: u32) -> Option<&PubKey> {
        self.subkeys
            .iter()
            .filter(|k| k.can_encrypt() && k.usable(now))
            .max_by_key(|k| k.created)
            .or_else(|| if self.primary.can_encrypt() && self.primary.usable(now) { Some(&self.primary) } else { None })
    }

    pub fn signing_key(&self, now: u32) -> Option<&PubKey> {
        self.subkeys
            .iter()
            .filter(|k| k.can_sign() && k.flags.is_some() && k.usable(now))
            .max_by_key(|k| k.created)
            .or_else(|| if self.primary.can_sign() && self.primary.usable(now) { Some(&self.primary) } else { None })
    }

    pub fn find(&self, key_id: &[u8; 8]) -> Option<&PubKey> {
        self.all_keys().find(|k| k.key_id() == *key_id)
    }

    pub fn display(&self) -> String {
        self.uids.first().cloned().unwrap_or_else(|| self.fingerprint_hex())
    }
}

/// Subpacket values we care about, from one signature's subpacket areas.
fn subpackets(area: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    let mut d = area;
    while !d.is_empty() {
        let l0 = d[0] as usize;
        let (len, hdr) = if l0 < 192 {
            (l0, 1)
        } else if l0 < 255 {
            if d.len() < 2 {
                break;
            }
            (((l0 - 192) << 8) + d[1] as usize + 192, 2)
        } else {
            if d.len() < 5 {
                break;
            }
            (u32::from_be_bytes([d[1], d[2], d[3], d[4]]) as usize, 5)
        };
        if len == 0 || d.len() < hdr + len {
            break;
        }
        out.push((d[hdr] & 0x7f, &d[hdr + 1..hdr + len]));
        d = &d[hdr + len..];
    }
    out
}

pub(crate) fn sig_subpackets(body: &[u8]) -> Option<(Vec<(u8, &[u8])>, u8)> {
    if body.len() < 6 || body[0] != 4 {
        return None;
    }
    let hl = u16::from_be_bytes([body[4], body[5]]) as usize;
    let hashed = body.get(6..6 + hl)?;
    let ul = u16::from_be_bytes([*body.get(6 + hl)?, *body.get(7 + hl)?]) as usize;
    let unhashed = body.get(8 + hl..8 + hl + ul)?;
    let mut v = subpackets(hashed);
    v.extend(subpackets(unhashed));
    Some((v, body[1]))
}

/// Parse a transferable public key stream (binary packets).
pub fn parse_certs(data: &[u8]) -> Result<Vec<Cert>, Error> {
    let packets = read_packets(data)?;
    let mut certs: Vec<Cert> = Vec::new();
    let mut raw_start = 0usize;
    // Re-serialise packets to build `raw` per certificate.
    let mut raws: Vec<Vec<u8>> = Vec::new();
    #[derive(PartialEq, Clone, Copy)]
    enum Ctx {
        None,
        Primary,
        Sub(usize),
        Uid,
    }
    let mut ctx = Ctx::None;
    let _ = &mut raw_start;
    for p in &packets {
        let enc = packet(p.tag, &p.body);
        match p.tag {
            6 | 5 => {
                let (pk, _) = parse_public(&p.body)?;
                certs.push(Cert { primary: pk, uids: Vec::new(), subkeys: Vec::new(), raw: Vec::new() });
                raws.push(enc);
                ctx = Ctx::Primary;
                continue;
            }
            _ => {}
        }
        let Some(cert) = certs.last_mut() else { continue };
        raws.last_mut().unwrap().extend_from_slice(&enc);
        match p.tag {
            13 => {
                cert.uids.push(String::from_utf8_lossy(&p.body).into_owned());
                ctx = Ctx::Uid;
            }
            14 | 7 => {
                if let Ok((pk, _)) = parse_public(&p.body) {
                    cert.subkeys.push(pk);
                    ctx = Ctx::Sub(cert.subkeys.len() - 1);
                } else {
                    ctx = Ctx::None;
                }
            }
            2 => {
                let Some((subs, sigtype)) = sig_subpackets(&p.body) else { continue };
                let target: Option<&mut PubKey> = match ctx {
                    Ctx::Sub(i) => cert.subkeys.get_mut(i),
                    Ctx::Primary | Ctx::Uid => Some(&mut cert.primary),
                    Ctx::None => None,
                };
                let Some(key) = target else { continue };
                match sigtype {
                    0x20 | 0x28 => key.revoked = true,
                    0x18 | 0x13 | 0x10 | 0x11 | 0x12 | 0x1f => {
                        for (t, v) in subs {
                            match (t, v.len()) {
                                (27, n) if n >= 1 => key.flags = Some(v[0]),
                                (9, 4) => key.expires = u32::from_be_bytes([v[0], v[1], v[2], v[3]]),
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    for (c, r) in certs.iter_mut().zip(raws) {
        c.raw = r;
    }
    Ok(certs)
}

// ── Secret keys ─────────────────────────────────────────────────────────────

#[derive(Clone)]
pub enum Secret {
    Rsa(RsaPrivate),
    Ed25519([u8; 32]),
    /// X25519 scalar, little endian as used by the function.
    Cv25519([u8; 32]),
}

#[derive(Clone)]
pub struct SecretKey {
    pub public: PubKey,
    pub secret: Secret,
}

pub struct SecretCert {
    pub cert: Cert,
    /// Primary key and subkeys with their secret parts.
    pub keys: Vec<SecretKey>,
}

impl SecretCert {
    pub fn key(&self, key_id: &[u8; 8]) -> Option<&SecretKey> {
        self.keys.iter().find(|k| k.public.key_id() == *key_id)
    }

    pub fn signing_key(&self, now: u32) -> Option<&SecretKey> {
        let want = self.cert.signing_key(now)?.key_id();
        self.key(&want)
    }
}

fn s2k_key(data: &[u8], password: &[u8], key_len: usize) -> Result<(Vec<u8>, usize), Error> {
    let ty = *data.first().ok_or(Error::Format("S2K"))?;
    let h = Hash::from_pgp_id(*data.get(1).ok_or(Error::Format("S2K"))?).ok_or(Error::Unsupported("S2K hash"))?;
    let (salt, count, used): (&[u8], usize, usize) = match ty {
        0 => (&[], 0, 2),
        1 => (data.get(2..10).ok_or(Error::Format("S2K"))?, 0, 10),
        3 => {
            let c = *data.get(10).ok_or(Error::Format("S2K"))? as usize;
            (&data[2..10], (16 + (c & 15)) << ((c >> 4) + 6), 11)
        }
        _ => return Err(Error::Unsupported("S2K type")),
    };
    let mut unit = salt.to_vec();
    unit.extend_from_slice(password);
    let mut key = Vec::new();
    let mut preload = 0;
    while key.len() < key_len {
        let mut input: Vec<u8> = alloc::vec![0u8; preload];
        if ty == 3 {
            let total = count.max(unit.len());
            let mut n = 0;
            while n < total {
                let take = (total - n).min(unit.len());
                input.extend_from_slice(&unit[..take]);
                n += take;
            }
        } else {
            input.extend_from_slice(&unit);
        }
        key.extend_from_slice(&h.digest(&input));
        preload += 1;
    }
    key.truncate(key_len);
    Ok((key, used))
}

fn key_len(sym: u8) -> Result<usize, Error> {
    match sym {
        7 => Ok(16),
        8 => Ok(24),
        9 => Ok(32),
        _ => Err(Error::Unsupported("secret key cipher (only AES)")),
    }
}

fn pad32(b: &[u8]) -> Result<[u8; 32], Error> {
    if b.len() > 32 {
        return Err(Error::Format("secret scalar"));
    }
    let mut o = [0u8; 32];
    o[32 - b.len()..].copy_from_slice(b);
    Ok(o)
}

fn parse_secret_material(public: &PubKey, mut d: &[u8]) -> Result<Secret, Error> {
    match &public.material {
        Material::Rsa { n, e } => {
            let dd = BigUint::from_be_bytes(read_mpi(&mut d)?);
            let p = BigUint::from_be_bytes(read_mpi(&mut d)?);
            let q = BigUint::from_be_bytes(read_mpi(&mut d)?);
            let one = BigUint::one();
            let dp = dd.rem(&p.sub(&one));
            let dq = dd.rem(&q.sub(&one));
            // q^-1 mod p by Fermat (p is prime)
            let qinv = q.rem(&p).powmod(&p.sub(&BigUint::from_u64(2)), &p);
            Ok(Secret::Rsa(RsaPrivate { public: RsaPublic::from_be(n, e), d: dd, p, q, dp, dq, qinv }))
        }
        Material::Ed25519(_) => Ok(Secret::Ed25519(pad32(read_mpi(&mut d)?)?)),
        Material::Cv25519 { .. } => {
            let mut s = pad32(read_mpi(&mut d)?)?;
            s.reverse();
            Ok(Secret::Cv25519(s))
        }
        _ => Err(Error::Unsupported("secret key algorithm")),
    }
}

fn parse_secret_packet(body: &[u8], passphrase: &str) -> Result<SecretKey, Error> {
    let (public, used) = parse_public(body)?;
    let rest = &body[used..];
    let usage = *rest.first().ok_or(Error::Format("secret key"))?;
    let material = match usage {
        0 => {
            let m = &rest[1..];
            if m.len() < 2 {
                return Err(Error::Format("secret key"));
            }
            let (data, chk) = m.split_at(m.len() - 2);
            let sum: u32 = data.iter().map(|b| *b as u32).sum::<u32>() & 0xffff;
            if sum != u16::from_be_bytes([chk[0], chk[1]]) as u32 {
                return Err(Error::Format("secret key checksum"));
            }
            parse_secret_material(&public, data)?
        }
        254 | 255 => {
            let sym = *rest.get(1).ok_or(Error::Format("secret key"))?;
            let (key, s2k_used) = s2k_key(&rest[2..], passphrase.as_bytes(), key_len(sym)?)?;
            let ivpos = 2 + s2k_used;
            let iv: [u8; 16] = rest.get(ivpos..ivpos + 16).ok_or(Error::Format("secret key"))?.try_into().unwrap();
            let enc = &rest[ivpos + 16..];
            let plain = aes::cfb(&key, &iv, enc, true).ok_or(Error::Format("AES"))?;
            if usage == 254 {
                if plain.len() < 20 {
                    return Err(Error::Format("secret key"));
                }
                let (data, chk) = plain.split_at(plain.len() - 20);
                if Hash::Sha1.digest(data) != chk {
                    return Err(Error::BadPassphrase);
                }
                parse_secret_material(&public, data)?
            } else {
                let (data, chk) = plain.split_at(plain.len() - 2);
                let sum: u32 = data.iter().map(|b| *b as u32).sum::<u32>() & 0xffff;
                if sum != u16::from_be_bytes([chk[0], chk[1]]) as u32 {
                    return Err(Error::BadPassphrase);
                }
                parse_secret_material(&public, data)?
            }
        }
        _ => return Err(Error::Unsupported("secret key protection")),
    };
    Ok(SecretKey { public, secret: material })
}

/// Parse transferable secret keys (binary). Keys without usable secret
/// material (smart card stubs) are skipped.
pub fn parse_secret_certs(data: &[u8], passphrase: &str) -> Result<Vec<SecretCert>, Error> {
    let packets = read_packets(data)?;
    // Public view: turn secret packets into public ones to reuse parse_certs.
    let mut public_stream = Vec::new();
    for p in &packets {
        match p.tag {
            5 | 7 => {
                let (_, used) = parse_public(&p.body)?;
                public_stream.extend_from_slice(&packet(if p.tag == 5 { 6 } else { 14 }, &p.body[..used]));
            }
            6 | 14 => {}
            _ => public_stream.extend_from_slice(&packet(p.tag, &p.body)),
        }
    }
    let certs = parse_certs(&public_stream)?;
    let mut out: Vec<SecretCert> = Vec::new();
    let mut idx = 0usize;
    let mut cur: Option<usize> = None;
    for p in &packets {
        if p.tag == 5 {
            cur = Some(idx);
            idx += 1;
            out.push(SecretCert { cert: certs.get(idx - 1).cloned().ok_or(Error::Format("key"))?, keys: Vec::new() });
        }
        if p.tag == 5 || p.tag == 7 {
            let Some(i) = cur else { continue };
            let sk = parse_secret_packet(&p.body, passphrase)?;
            // Take flags / expiry / revocation from the certificate's public view.
            let mut sk = sk;
            if let Some(pk) = out[i].cert.all_keys().find(|k| k.fpr == sk.public.fpr) {
                sk.public = pk.clone();
            }
            out[i].keys.push(sk);
        }
    }
    Ok(out)
}
