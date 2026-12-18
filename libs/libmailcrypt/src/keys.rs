// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Importing S/MIME identities: PEM (PKCS#1, PKCS#8, encrypted PKCS#8) and
//! PKCS#12 / PFX files.

use alloc::string::String;
use alloc::vec::Vec;

use crate::aes;
use crate::asn1::{self, Der};
use crate::codec;
use crate::hash::{self, Hash};
use crate::rsa::RsaPrivate;
use crate::x509::Cert;
use crate::Error;

/// A certificate with its private key.
pub struct Identity {
    pub cert: Cert,
    /// Intermediate certificates that came with it.
    pub chain: Vec<Cert>,
    pub key: RsaPrivate,
}

fn prf_hash(oid: &str) -> Option<Hash> {
    match oid {
        "1.2.840.113549.2.7" => Some(Hash::Sha1),
        "1.2.840.113549.2.9" => Some(Hash::Sha256),
        "1.2.840.113549.2.10" => Some(Hash::Sha384),
        "1.2.840.113549.2.11" => Some(Hash::Sha512),
        _ => None,
    }
}

/// Decrypt a PBES2 `AlgorithmIdentifier` + data (PBKDF2 and AES-CBC only).
fn pbes2_decrypt(alg: &Der, data: &[u8], password: &str) -> Result<Vec<u8>, Error> {
    let ac = alg.children();
    if ac.len() < 2 || asn1::oid_string(ac[0].value) != "1.2.840.113549.1.5.13" {
        return Err(Error::Unsupported("password based encryption (only PBES2 with AES)"));
    }
    let p = ac[1].children();
    if p.len() != 2 {
        return Err(Error::Format("PBES2 parameters"));
    }
    let kdf = p[0].children();
    if kdf.len() != 2 || asn1::oid_string(kdf[0].value) != "1.2.840.113549.1.5.12" {
        return Err(Error::Unsupported("key derivation function"));
    }
    let kp = kdf[1].children();
    let salt = kp.first().ok_or(Error::Format("PBKDF2 salt"))?.value;
    let iter = kp.get(1).map(|i| asn1::uint_bytes(i.value).iter().fold(0u32, |a, b| a << 8 | *b as u32)).unwrap_or(0);
    let mut prf = Hash::Sha1;
    for x in &kp[2..] {
        if x.tag == asn1::SEQUENCE {
            if let Some(o) = x.children().first() {
                prf = prf_hash(&asn1::oid_string(o.value)).ok_or(Error::Unsupported("PBKDF2 hash"))?;
            }
        }
    }
    let enc = p[1].children();
    let key_len = match asn1::oid_string(enc.first().ok_or(Error::Format("cipher"))?.value).as_str() {
        "2.16.840.1.101.3.4.1.2" => 16,
        "2.16.840.1.101.3.4.1.22" => 24,
        "2.16.840.1.101.3.4.1.42" => 32,
        _ => return Err(Error::Unsupported("encryption cipher (only AES-CBC)")),
    };
    let iv = enc.get(1).ok_or(Error::Format("IV"))?.value;
    let key = hash::pbkdf2(prf, password.as_bytes(), salt, iter, key_len);
    aes::cbc_decrypt(&key, iv, data).ok_or(Error::BadPassphrase)
}

/// `PrivateKeyInfo` -> RSA key.
fn rsa_from_pkcs8(der: &[u8]) -> Result<RsaPrivate, Error> {
    let top = asn1::parse(der).ok_or(Error::Format("PKCS#8"))?;
    let c = top.children();
    if c.len() < 3 {
        return Err(Error::Format("PKCS#8"));
    }
    let alg = asn1::oid_string(c[1].children().first().ok_or(Error::Format("PKCS#8"))?.value);
    if alg != "1.2.840.113549.1.1.1" {
        return Err(Error::Unsupported("private key type (only RSA)"));
    }
    RsaPrivate::from_pkcs1(c[2].value).ok_or(Error::Format("RSA key"))
}

/// `EncryptedPrivateKeyInfo` -> RSA key.
fn rsa_from_encrypted_pkcs8(der: &[u8], password: &str) -> Result<RsaPrivate, Error> {
    let top = asn1::parse(der).ok_or(Error::Format("PKCS#8"))?;
    let c = top.children();
    if c.len() != 2 {
        return Err(Error::Format("encrypted PKCS#8"));
    }
    let plain = pbes2_decrypt(&c[0], c[1].value, password)?;
    rsa_from_pkcs8(&plain).map_err(|_| Error::BadPassphrase)
}

/// Read certificates and the first RSA key of a PEM text.
pub fn from_pem(text: &str, password: &str) -> Result<(Vec<Cert>, Option<RsaPrivate>), Error> {
    let mut certs = Vec::new();
    let mut key = None;
    for (label, data) in codec::pem_blocks(text) {
        match label.as_str() {
            "CERTIFICATE" | "TRUSTED CERTIFICATE" => {
                if let Some(c) = Cert::parse(&data) {
                    certs.push(c);
                }
            }
            "RSA PRIVATE KEY" => key = Some(RsaPrivate::from_pkcs1(&data).ok_or(Error::Format("RSA key"))?),
            "PRIVATE KEY" => key = Some(rsa_from_pkcs8(&data)?),
            "ENCRYPTED PRIVATE KEY" => key = Some(rsa_from_encrypted_pkcs8(&data, password)?),
            _ => {}
        }
    }
    Ok((certs, key))
}

/// Split certificates into the end-entity certificate matching `key` and the rest.
fn assemble(mut certs: Vec<Cert>, key: RsaPrivate) -> Result<Identity, Error> {
    let n = key.public.n.to_be_bytes();
    let pos = certs
        .iter()
        .position(|c| matches!(&c.key, crate::x509::PublicKey::Rsa(k) if k.n.to_be_bytes() == n))
        .ok_or(Error::NoKey)?;
    let cert = certs.remove(pos);
    Ok(Identity { cert, chain: certs, key })
}

pub fn identity_from_pem(text: &str, password: &str) -> Result<Identity, Error> {
    let (certs, key) = from_pem(text, password)?;
    assemble(certs, key.ok_or(Error::NoKey)?)
}

/// PKCS#12 with modern (PBES2 / AES) encryption.
pub fn identity_from_pkcs12(der: &[u8], password: &str) -> Result<Identity, Error> {
    let pfx = asn1::parse(der).ok_or(Error::Format("PKCS#12"))?;
    let c = pfx.children();
    if c.len() < 2 {
        return Err(Error::Format("PKCS#12"));
    }
    let auth = c[1].children();
    let safe = auth.get(1).and_then(|x| x.children().into_iter().next()).ok_or(Error::Format("PKCS#12"))?;
    let authsafe = asn1::parse(&safe.octets()).ok_or(Error::Format("PKCS#12"))?.children().into_iter().map(|d| d.full.to_vec()).collect::<Vec<_>>();
    let mut certs = Vec::new();
    let mut key = None;
    for ci in authsafe {
        let ci = asn1::parse(&ci).ok_or(Error::Format("PKCS#12"))?;
        let cc = ci.children();
        if cc.len() < 2 {
            continue;
        }
        let body = cc[1].children().into_iter().next().ok_or(Error::Format("PKCS#12"))?;
        let safe_contents: Vec<u8> = match asn1::oid_string(cc[0].value).as_str() {
            "1.2.840.113549.1.7.1" => body.octets(),
            "1.2.840.113549.1.7.6" => {
                // EncryptedData { version, EncryptedContentInfo { type, alg, [0] data } }
                let eci = body.children().get(1).copied().ok_or(Error::Format("PKCS#12"))?.children();
                if eci.len() < 3 {
                    return Err(Error::Format("PKCS#12"));
                }
                pbes2_decrypt(&eci[1], &eci[2].octets(), password)?
            }
            _ => continue,
        };
        let bags = asn1::parse(&safe_contents).ok_or(Error::Format("PKCS#12 bags"))?;
        for bag in bags.children() {
            let bc = bag.children();
            if bc.len() < 2 {
                continue;
            }
            let value = bc[1].children().into_iter().next();
            let Some(value) = value else { continue };
            match asn1::oid_string(bc[0].value).as_str() {
                "1.2.840.113549.1.12.10.1.3" => {
                    let cb = value.children();
                    if let Some(der) = cb.get(1).and_then(|x| x.children().into_iter().next()) {
                        if let Some(cert) = Cert::parse(&der.octets()) {
                            certs.push(cert);
                        }
                    }
                }
                "1.2.840.113549.1.12.10.1.1" => key = Some(rsa_from_pkcs8(value.full)?),
                "1.2.840.113549.1.12.10.1.2" => key = Some(rsa_from_encrypted_pkcs8(value.full, password)?),
                _ => {}
            }
        }
    }
    assemble(certs, key.ok_or(Error::NoKey)?)
}

/// Names of a certificate for lists: "Name <mail>".
pub fn describe(c: &Cert) -> String {
    match c.emails.first() {
        Some(e) if !c.subject.is_empty() => alloc::format!("{} <{}>", c.subject, e),
        Some(e) => e.clone(),
        None => c.subject.clone(),
    }
}
