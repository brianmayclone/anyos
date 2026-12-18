// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! X.509 certificates: the fields S/MIME needs, signature checks and chain
//! validation against a set of trusted certificates.

use alloc::string::String;
use alloc::vec::Vec;
use libtls::crypto::p256::{self, P256Point};

use crate::asn1::{self, Der};
use crate::hash::Hash;
use crate::rsa::RsaPublic;

#[derive(Clone)]
pub enum PublicKey {
    Rsa(RsaPublic),
    /// Uncompressed SEC1 point of a P-256 key.
    EcP256(Vec<u8>),
    Ed25519([u8; 32]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SigAlg {
    Rsa(Hash),
    Ecdsa(Hash),
    Ed25519,
    /// `rsaEncryption` / `ecPublicKey`: the hash comes from elsewhere (CMS).
    KeyOnly,
    Unknown,
}

pub fn sig_alg_from_oid(oid: &str) -> SigAlg {
    match oid {
        "1.2.840.113549.1.1.5" => SigAlg::Rsa(Hash::Sha1),
        "1.2.840.113549.1.1.11" => SigAlg::Rsa(Hash::Sha256),
        "1.2.840.113549.1.1.12" => SigAlg::Rsa(Hash::Sha384),
        "1.2.840.113549.1.1.13" => SigAlg::Rsa(Hash::Sha512),
        "1.2.840.10045.4.1" => SigAlg::Ecdsa(Hash::Sha1),
        "1.2.840.10045.4.3.2" => SigAlg::Ecdsa(Hash::Sha256),
        "1.2.840.10045.4.3.3" => SigAlg::Ecdsa(Hash::Sha384),
        "1.2.840.10045.4.3.4" => SigAlg::Ecdsa(Hash::Sha512),
        "1.3.101.112" => SigAlg::Ed25519,
        "1.2.840.113549.1.1.1" | "1.2.840.10045.2.1" => SigAlg::KeyOnly,
        _ => SigAlg::Unknown,
    }
}

#[derive(Clone)]
pub struct Cert {
    pub der: Vec<u8>,
    tbs: Vec<u8>,
    pub serial: Vec<u8>,
    /// DER of the issuer / subject names (compared byte for byte).
    pub issuer_der: Vec<u8>,
    pub subject_der: Vec<u8>,
    pub subject: String,
    pub issuer: String,
    pub emails: Vec<String>,
    pub not_before: i64,
    pub not_after: i64,
    pub key: PublicKey,
    pub sig_alg: SigAlg,
    sig: Vec<u8>,
    pub is_ca: bool,
    /// Key usage bit string as number (bit 0 = 0x8000), None if absent.
    pub key_usage: Option<u16>,
    pub ski: Vec<u8>,
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn parse_time(d: &Der) -> Option<i64> {
    let s = core::str::from_utf8(d.value).ok()?;
    let digits = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, rest) = if d.tag == 0x17 {
        let yy = digits(0, 2)?;
        (if yy >= 50 { 1900 + yy } else { 2000 + yy }, 2)
    } else {
        (digits(0, 4)?, 4)
    };
    let (mo, da, h, mi) = (digits(rest, rest + 2)?, digits(rest + 2, rest + 4)?, digits(rest + 4, rest + 6)?, digits(rest + 6, rest + 8)?);
    let sec = digits(rest + 8, rest + 10).unwrap_or(0);
    Some(days_from_civil(y, mo, da) * 86400 + h * 3600 + mi * 60 + sec)
}

/// `(oid, text)` pairs of a Name.
fn name_entries(name: &Der) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for rdn in name.children() {
        for atv in rdn.children() {
            let c = atv.children();
            if c.len() == 2 && c[0].tag == asn1::OID {
                out.push((asn1::oid_string(c[0].value), String::from_utf8_lossy(c[1].value).into_owned()));
            }
        }
    }
    out
}

fn name_text(name: &Der) -> (String, Vec<String>) {
    let e = name_entries(name);
    let find = |o: &str| e.iter().find(|x| x.0 == o).map(|x| x.1.clone());
    let emails: Vec<String> = e.iter().filter(|x| x.0 == "1.2.840.113549.1.9.1").map(|x| x.1.clone()).collect();
    let text = find("2.5.4.3").or_else(|| find("2.5.4.10")).or_else(|| emails.first().cloned()).unwrap_or_default();
    (text, emails)
}

pub fn parse_spki(spki: &Der) -> Option<PublicKey> {
    let c = spki.children();
    if c.len() != 2 {
        return None;
    }
    let alg = c[0].children();
    let oid = asn1::oid_string(alg.first()?.value);
    let bits = c[1].value.get(1..)?;
    match oid.as_str() {
        "1.2.840.113549.1.1.1" => Some(PublicKey::Rsa(RsaPublic::from_pkcs1(bits)?)),
        "1.2.840.10045.2.1" => {
            let curve = asn1::oid_string(alg.get(1)?.value);
            if curve == "1.2.840.10045.3.1.7" && bits.len() == 65 {
                Some(PublicKey::EcP256(bits.to_vec()))
            } else {
                None
            }
        }
        "1.3.101.112" if bits.len() == 32 => {
            let mut k = [0u8; 32];
            k.copy_from_slice(bits);
            Some(PublicKey::Ed25519(k))
        }
        _ => None,
    }
}

impl Cert {
    pub fn parse(der: &[u8]) -> Option<Cert> {
        let top = asn1::parse(der)?;
        let parts = top.children();
        if top.tag != asn1::SEQUENCE || parts.len() != 3 {
            return None;
        }
        let tbs = parts[0];
        let mut f = tbs.children();
        if f.is_empty() {
            return None;
        }
        if f[0].tag == 0xa0 {
            f.remove(0); // version
        }
        if f.len() < 6 {
            return None;
        }
        let serial = asn1::uint_bytes(f[0].value).to_vec();
        let issuer = f[2];
        let validity = f[3].children();
        let subject = f[4];
        let spki = f[5];
        let (subject_text, mut emails) = name_text(&subject);
        let (issuer_text, _) = name_text(&issuer);
        let mut is_ca = false;
        let mut key_usage = None;
        let mut ski = Vec::new();
        for ext in f.iter().skip(6).filter(|x| x.tag == 0xa3) {
            for e in ext.children().iter().flat_map(|s| s.children()) {
                let ec = e.children();
                if ec.len() < 2 {
                    continue;
                }
                let value = ec.last().unwrap().value;
                let Some(inner) = asn1::parse(value) else { continue };
                match asn1::oid_string(ec[0].value).as_str() {
                    "2.5.29.17" => {
                        for g in inner.children() {
                            if g.tag == 0x81 {
                                emails.push(String::from_utf8_lossy(g.value).into_owned());
                            }
                        }
                    }
                    "2.5.29.19" => {
                        is_ca = inner.children().first().map_or(false, |b| b.tag == 0x01 && b.value.first() == Some(&0xff));
                    }
                    "2.5.29.15" if inner.tag == asn1::BIT_STRING && inner.value.len() >= 2 => {
                        let hi = inner.value[1] as u16;
                        let lo = *inner.value.get(2).unwrap_or(&0) as u16;
                        key_usage = Some(hi << 8 | lo);
                    }
                    "2.5.29.14" => ski = inner.value.to_vec(),
                    _ => {}
                }
            }
        }
        emails.dedup();
        let alg_oid = asn1::oid_string(parts[1].children().first()?.value);
        Some(Cert {
            der: der[..top.full.len()].to_vec(),
            tbs: tbs.full.to_vec(),
            serial,
            issuer_der: issuer.full.to_vec(),
            subject_der: subject.full.to_vec(),
            subject: subject_text,
            issuer: issuer_text,
            emails,
            not_before: parse_time(validity.first()?)?,
            not_after: parse_time(validity.get(1)?)?,
            key: parse_spki(&spki)?,
            sig_alg: sig_alg_from_oid(&alg_oid),
            sig: parts[2].value.get(1..)?.to_vec(),
            is_ca,
            key_usage,
            ski,
        })
    }

    /// SHA-1 fingerprint, hex.
    pub fn fingerprint(&self) -> String {
        crate::codec::hex(&Hash::Sha256.digest(&self.der))
    }

    pub fn has_email(&self, addr: &str) -> bool {
        self.emails.iter().any(|e| e.eq_ignore_ascii_case(addr))
    }

    fn signed_by(&self, issuer: &Cert) -> bool {
        verify_signature(&issuer.key, self.sig_alg, None, &self.tbs, &self.sig)
    }

    pub fn self_signed(&self) -> bool {
        self.issuer_der == self.subject_der && self.signed_by(self)
    }
}

/// Check `sig` over `data`. `cms_hash` is the digest algorithm of a CMS
/// signer for `KeyOnly` algorithms.
pub fn verify_signature(key: &PublicKey, alg: SigAlg, cms_hash: Option<Hash>, data: &[u8], sig: &[u8]) -> bool {
    match (key, alg) {
        (PublicKey::Rsa(k), SigAlg::Rsa(h)) => k.verify(h, &h.digest(data), sig),
        (PublicKey::Rsa(k), SigAlg::KeyOnly) => match cms_hash {
            Some(h) => k.verify(h, &h.digest(data), sig),
            None => false,
        },
        (PublicKey::EcP256(pt), SigAlg::Ecdsa(h)) => ecdsa(pt, h, data, sig),
        (PublicKey::EcP256(pt), SigAlg::KeyOnly) => cms_hash.map_or(false, |h| ecdsa(pt, h, data, sig)),
        (PublicKey::Ed25519(k), SigAlg::Ed25519) => crate::ed25519::verify(k, data, sig),
        _ => false,
    }
}

fn ecdsa(point: &[u8], h: Hash, data: &[u8], sig: &[u8]) -> bool {
    let Some(pt) = P256Point::from_uncompressed(point) else { return false };
    let Some((r, s)) = p256::parse_ecdsa_der(sig) else { return false };
    let mut digest = h.digest(data);
    digest.truncate(32);
    p256::ecdsa_verify(&pt, &digest, &r, &s)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chain {
    /// Leads to a certificate the user trusts.
    Trusted,
    /// Signatures fine, but no trusted anchor (self-signed or unknown issuer).
    Untrusted,
    Expired,
    Broken,
}

/// Validate `leaf` against `trusted` anchors using `extra` intermediates.
pub fn verify_chain(leaf: &Cert, extra: &[Cert], trusted: &[Cert], now: i64) -> Chain {
    let mut cur = leaf.clone();
    let mut expired = false;
    for _ in 0..8 {
        if now != 0 && (now < cur.not_before || now > cur.not_after) {
            expired = true;
        }
        if trusted.iter().any(|t| t.der == cur.der) {
            return if expired { Chain::Expired } else { Chain::Trusted };
        }
        let issuer = trusted
            .iter()
            .chain(extra.iter())
            .find(|c| c.subject_der == cur.issuer_der && c.der != cur.der && cur.signed_by(c));
        match issuer {
            Some(i) => {
                if let Some(ku) = i.key_usage {
                    if ku & 0x0400 == 0 {
                        return Chain::Broken; // keyCertSign missing
                    }
                }
                cur = i.clone();
            }
            None => {
                return if cur.issuer_der == cur.subject_der && !cur.signed_by(&cur) { Chain::Broken } else { Chain::Untrusted };
            }
        }
    }
    Chain::Untrusted
}

/// `YYMMDDHHMMSSZ` of an epoch value (UTCTime for CMS signing time).
pub fn utc_time(epoch: i64) -> String {
    let days = epoch.div_euclid(86400);
    let rem = epoch.rem_euclid(86400);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    alloc::format!("{:02}{:02}{:02}{:02}{:02}{:02}Z", y % 100, m, d, rem / 3600, rem % 3600 / 60, rem % 60)
}

/// Epoch of a UTCTime / GeneralizedTime content.
pub fn parse_utc(text: &[u8], generalized: bool) -> Option<i64> {
    let tag = if generalized { 0x18 } else { 0x17 };
    parse_time(&Der { tag, value: text, full: text })
}
