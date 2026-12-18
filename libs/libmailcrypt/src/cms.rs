// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Cryptographic Message Syntax (RFC 5652) for S/MIME: SignedData and
//! EnvelopedData, reading and writing.

use alloc::string::String;
use alloc::vec::Vec;

use crate::aes;
use crate::asn1::{self, Der};
use crate::hash::Hash;
use crate::rsa::RsaPrivate;
use crate::x509::{self, Cert, Chain};
use crate::{Error, RandomFn};

const OID_DATA: &str = "1.2.840.113549.1.7.1";
const OID_SIGNED: &str = "1.2.840.113549.1.7.2";
const OID_ENVELOPED: &str = "1.2.840.113549.1.7.3";
const OID_CONTENT_TYPE: &str = "1.2.840.113549.1.9.3";
const OID_MESSAGE_DIGEST: &str = "1.2.840.113549.1.9.4";
const OID_SIGNING_TIME: &str = "1.2.840.113549.1.9.5";
const OID_RSA: &str = "1.2.840.113549.1.1.1";

/// Result for one signer of a SignedData.
#[derive(Clone)]
pub struct SignerResult {
    pub cert: Option<Cert>,
    /// Digest and signature are correct.
    pub valid: bool,
    pub chain: Chain,
    pub signing_time: Option<i64>,
    pub reason: &'static str,
}

pub struct Verified {
    pub signers: Vec<SignerResult>,
    /// Content of an opaque (non-detached) signature.
    pub content: Option<Vec<u8>>,
    /// All certificates that came with the message.
    pub certs: Vec<Cert>,
}

fn content_info(der: &[u8]) -> Result<(String, Der<'_>), Error> {
    let top = asn1::parse(der).ok_or(Error::Format("CMS: not DER"))?;
    let c = top.children();
    if c.len() < 2 || c[0].tag != asn1::OID {
        return Err(Error::Format("CMS: bad ContentInfo"));
    }
    let inner = c[1].children().into_iter().next().ok_or(Error::Format("CMS: empty content"))?;
    Ok((asn1::oid_string(c[0].value), inner))
}

/// Matches `IssuerAndSerialNumber` / `[0] SubjectKeyIdentifier`.
fn sid_matches(sid: &Der, cert: &Cert) -> bool {
    if sid.tag == 0x80 {
        return !cert.ski.is_empty() && sid.value == cert.ski.as_slice();
    }
    let c = sid.children();
    c.len() == 2 && c[0].full == cert.issuer_der.as_slice() && asn1::uint_bytes(c[1].value) == cert.serial.as_slice()
}

fn certs_of(set: &Der) -> Vec<Cert> {
    set.children().iter().filter(|c| c.tag == asn1::SEQUENCE).filter_map(|c| Cert::parse(c.full)).collect()
}

/// Verify a SignedData. `detached` is the signed content for a detached
/// signature. `known` are further certificates that may belong to signers.
pub fn verify_signed(p7: &[u8], detached: Option<&[u8]>, known: &[Cert], trusted: &[Cert], now: i64) -> Result<Verified, Error> {
    let (oid, sd) = content_info(p7)?;
    if oid != OID_SIGNED {
        return Err(Error::Format("CMS: not SignedData"));
    }
    let f = sd.children();
    if f.len() < 4 {
        return Err(Error::Format("CMS: short SignedData"));
    }
    let encap = f[2].children();
    let embedded = encap.get(1).and_then(|e| e.children().into_iter().next()).map(|o| o.octets());
    let content: Vec<u8> = match (detached, &embedded) {
        (Some(d), _) => d.to_vec(),
        (None, Some(e)) => e.clone(),
        _ => return Err(Error::Format("CMS: no content")),
    };
    let mut certs = Vec::new();
    let mut signer_set = None;
    for x in &f[3..] {
        match x.tag {
            0xa0 => certs = certs_of(x),
            0x31 => signer_set = Some(*x),
            _ => {}
        }
    }
    let signer_set = signer_set.ok_or(Error::Format("CMS: no signers"))?;
    let mut pool: Vec<Cert> = certs.clone();
    pool.extend_from_slice(known);

    let mut signers = Vec::new();
    for si in signer_set.children() {
        signers.push(check_signer(&si, &content, &pool, trusted, now));
    }
    if signers.is_empty() {
        return Err(Error::Format("CMS: no signers"));
    }
    Ok(Verified { signers, content: if detached.is_none() { embedded } else { None }, certs })
}

fn check_signer(si: &Der, content: &[u8], pool: &[Cert], trusted: &[Cert], now: i64) -> SignerResult {
    let fail = |cert: Option<Cert>, reason: &'static str| SignerResult { cert, valid: false, chain: Chain::Broken, signing_time: None, reason };
    let c = si.children();
    if c.len() < 5 {
        return fail(None, "malformed signer");
    }
    let sid = c[1];
    let Some(cert) = pool.iter().chain(trusted.iter()).find(|k| sid_matches(&sid, k)).cloned() else {
        return fail(None, "signer certificate missing");
    };
    let hash = match c[2].children().first().and_then(|a| Hash::from_oid(a.value)) {
        Some(h) => h,
        None => return fail(Some(cert), "unsupported digest algorithm"),
    };
    let mut idx = 3;
    let mut signed_attrs = None;
    if c[idx].tag == 0xa0 {
        signed_attrs = Some(c[idx]);
        idx += 1;
    }
    let (Some(alg), Some(sig)) = (c.get(idx), c.get(idx + 1)) else { return fail(Some(cert), "malformed signer") };
    let sig_alg = alg.children().first().map(|o| x509::sig_alg_from_oid(&asn1::oid_string(o.value))).unwrap_or(x509::SigAlg::Unknown);
    // RSA signatures name rsaEncryption or sha*WithRSA; both verify with the digest algorithm.
    let sig_alg = match sig_alg {
        x509::SigAlg::Rsa(_) => x509::SigAlg::KeyOnly,
        x509::SigAlg::Ecdsa(_) => x509::SigAlg::KeyOnly,
        o => o,
    };
    let mut signing_time = None;
    let signed_data: Vec<u8> = match signed_attrs {
        Some(attrs) => {
            let digest = hash.digest(content);
            let mut md_ok = false;
            for a in attrs.children() {
                let ac = a.children();
                if ac.len() != 2 {
                    continue;
                }
                let name = asn1::oid_string(ac[0].value);
                let val = ac[1].children();
                if name == OID_MESSAGE_DIGEST {
                    md_ok = val.first().map_or(false, |v| v.value == digest.as_slice());
                } else if name == OID_SIGNING_TIME {
                    signing_time = val.first().and_then(|v| x509::parse_utc(v.value, v.tag == 0x18));
                }
            }
            if !md_ok {
                return fail(Some(cert), "content digest mismatch");
            }
            // The signature covers the attributes encoded as an ordinary SET.
            let mut v = attrs.full.to_vec();
            v[0] = 0x31;
            v
        }
        None => content.to_vec(),
    };
    if !x509::verify_signature(&cert.key, sig_alg, Some(hash), &signed_data, &sig.octets()) {
        return fail(Some(cert), "signature mismatch");
    }
    let when = signing_time.unwrap_or(now);
    let chain = x509::verify_chain(&cert, pool, trusted, when);
    SignerResult { cert: Some(cert), valid: true, chain, signing_time, reason: "" }
}

// ── EnvelopedData ───────────────────────────────────────────────────────────

/// Decrypt an EnvelopedData with one of the RSA keys. `keys` pairs a
/// certificate (to find the recipient entry) with its private key.
pub fn decrypt_enveloped(p7: &[u8], keys: &[(Cert, RsaPrivate)]) -> Result<Vec<u8>, Error> {
    let (oid, ed) = content_info(p7)?;
    if oid != OID_ENVELOPED {
        return Err(Error::Format("CMS: not EnvelopedData"));
    }
    let f = ed.children();
    let mut idx = 1;
    if f.get(idx).map_or(false, |x| x.tag == 0xa0) {
        idx += 1; // originatorInfo
    }
    let recips = f.get(idx).ok_or(Error::Format("CMS: no recipients"))?;
    let eci = f.get(idx + 1).ok_or(Error::Format("CMS: no content"))?.children();
    if eci.len() < 3 {
        return Err(Error::Format("CMS: bad EncryptedContentInfo"));
    }
    let alg = eci[1].children();
    let alg_oid = asn1::oid_string(alg.first().ok_or(Error::Format("CMS: bad algorithm"))?.value);
    let iv = alg.get(1).map(|v| v.octets()).unwrap_or_default();
    let key_len = match alg_oid.as_str() {
        "2.16.840.1.101.3.4.1.2" => 16,
        "2.16.840.1.101.3.4.1.22" => 24,
        "2.16.840.1.101.3.4.1.42" => 32,
        "1.2.840.113549.3.7" => return Err(Error::Unsupported("3DES encrypted message")),
        _ => return Err(Error::Unsupported("content encryption algorithm")),
    };
    // encryptedContent [0] IMPLICIT OCTET STRING
    let enc = if eci[2].tag == 0x80 {
        eci[2].octets()
    } else {
        eci[2].children().first().map(|x| x.octets()).unwrap_or_default()
    };

    let mut tried = false;
    for ri in recips.children() {
        let rc = ri.children();
        if rc.len() < 4 || ri.tag != asn1::SEQUENCE {
            continue; // only KeyTransRecipientInfo
        }
        if asn1::oid_string(rc[2].children().first().map_or(&[][..], |o| o.value)) != OID_RSA {
            continue; // OAEP and key agreement are not supported
        }
        let wrapped = rc[3].octets();
        for (cert, key) in keys {
            if !sid_matches(&rc[1], cert) {
                continue;
            }
            tried = true;
            if let Ok(cek) = key.decrypt(&wrapped) {
                if cek.len() == key_len {
                    if let Some(plain) = aes::cbc_decrypt(&cek, &iv, &enc) {
                        return Ok(plain);
                    }
                }
            }
        }
    }
    if tried {
        Err(Error::BadSignature)
    } else {
        Err(Error::NoKey)
    }
}

/// Whether `p7` is addressed to the certificate.
pub fn is_recipient(p7: &[u8], cert: &Cert) -> bool {
    let Ok((_, ed)) = content_info(p7) else { return false };
    let f = ed.children();
    let idx = if f.get(1).map_or(false, |x| x.tag == 0xa0) { 2 } else { 1 };
    f.get(idx).map_or(false, |r| r.children().iter().any(|ri| ri.children().get(1).map_or(false, |sid| sid_matches(sid, cert))))
}

// ── Writing ─────────────────────────────────────────────────────────────────

fn alg_id(oid: &str, params: Option<Vec<u8>>) -> Vec<u8> {
    match params {
        Some(p) => asn1::seq(&[&asn1::oid(oid), &p]),
        None => asn1::seq(&[&asn1::oid(oid)]),
    }
}

fn attr(oid: &str, value: &[u8]) -> Vec<u8> {
    asn1::seq(&[&asn1::oid(oid), &asn1::set(&[value])])
}

fn issuer_serial(cert: &Cert) -> Vec<u8> {
    asn1::seq(&[&cert.issuer_der, &asn1::integer_u(&cert.serial)])
}

/// Detached SignedData (as `application/pkcs7-signature`) over `content`.
pub fn sign_detached(content: &[u8], cert: &Cert, chain: &[Cert], key: &RsaPrivate, now: i64, hash: Hash) -> Result<Vec<u8>, Error> {
    let digest = hash.digest(content);
    let mut attrs = alloc::vec![
        attr(OID_CONTENT_TYPE, &asn1::oid(OID_DATA)),
        attr(OID_SIGNING_TIME, &asn1::tlv(0x17, x509::utc_time(now).as_bytes())),
        attr(OID_MESSAGE_DIGEST, &asn1::octets(&digest)),
    ];
    attrs.sort();
    let attr_bytes: Vec<u8> = attrs.concat();
    let signed_set = asn1::tlv(0x31, &attr_bytes);
    let sig = key.sign(hash, &hash.digest(&signed_set))?;
    let digest_alg = alg_id_hash(hash);
    let signer = asn1::seq(&[
        &asn1::integer_small(1),
        &issuer_serial(cert),
        &digest_alg,
        &asn1::tlv(0xa0, &attr_bytes),
        &alg_id(OID_RSA, Some(asn1::null())),
        &asn1::octets(&sig),
    ]);
    let mut cert_bytes = cert.der.clone();
    for c in chain {
        cert_bytes.extend_from_slice(&c.der);
    }
    let signed = asn1::seq(&[
        &asn1::integer_small(1),
        &asn1::set(&[&digest_alg]),
        &asn1::seq(&[&asn1::oid(OID_DATA)]),
        &asn1::tlv(0xa0, &cert_bytes),
        &asn1::set(&[&signer]),
    ]);
    Ok(asn1::seq(&[&asn1::oid(OID_SIGNED), &asn1::context(0, &signed)]))
}

fn alg_id_hash(h: Hash) -> Vec<u8> {
    asn1::seq(&[&asn1::tlv(asn1::OID, h.oid()), &asn1::null()])
}

/// EnvelopedData (AES-256-CBC) for the given recipient certificates.
pub fn encrypt(content: &[u8], recipients: &[Cert], rng: RandomFn) -> Result<Vec<u8>, Error> {
    let mut cek = [0u8; 32];
    let mut iv = [0u8; 16];
    rng(&mut cek);
    rng(&mut iv);
    let enc = aes::cbc_encrypt(&cek, &iv, content).ok_or(Error::Format("AES"))?;
    let mut ris: Vec<Vec<u8>> = Vec::new();
    for r in recipients {
        let x509::PublicKey::Rsa(pk) = &r.key else {
            return Err(Error::Unsupported("recipient without RSA key"));
        };
        let wrapped = pk.encrypt(&cek, rng)?;
        ris.push(asn1::seq(&[
            &asn1::integer_small(0),
            &issuer_serial(r),
            &alg_id(OID_RSA, Some(asn1::null())),
            &asn1::octets(&wrapped),
        ]));
    }
    let ri_refs: Vec<&[u8]> = ris.iter().map(|v| v.as_slice()).collect();
    let eci = asn1::seq(&[
        &asn1::oid(OID_DATA),
        &alg_id("2.16.840.1.101.3.4.1.42", Some(asn1::octets(&iv))),
        &asn1::tlv(0x80, &enc),
    ]);
    let env = asn1::seq(&[&asn1::integer_small(0), &asn1::set(&ri_refs), &eci]);
    Ok(asn1::seq(&[&asn1::oid(OID_ENVELOPED), &asn1::context(0, &env)]))
}
