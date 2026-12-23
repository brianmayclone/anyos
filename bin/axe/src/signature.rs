//! APK signatures: scheme v2 and v3, and the JAR signature of older apps.
//! The result names the publisher: the SHA-256 digest of the certificate.
//! https://source.android.com/docs/security/features/apksigning
extern crate alloc;
use crate::repo::{hex, member};
use alloc::{string::String, vec::Vec};
use libtls::{
    crypto::{
        p256::{ecdsa_verify, parse_ecdsa_der},
        rsa::{verify_pkcs1_v15, HashAlgorithm},
        sha1::sha1,
        sha256::{sha256, Sha256},
        sha512::{sha512, Sha512},
    },
    x509::{asn1::parse_tlv, parse_certificate, PublicKey},
};
use libzip::zip::ZipReader;

const V2: u32 = 0x7109_871a;
const V3: u32 = 0xf053_68c0;
/// Attribute of a v2 signer: this file also had a block of the named scheme.
const STRIPPING: u32 = 0xbeef_f00d;
/// The Android version AXE provides.
const SDK: u32 = 34;
/// From this target version on Android refuses a JAR signature alone.
const BLOCK_REQUIRED: u32 = 30;

type Result<T> = core::result::Result<T, &'static str>;
const INVALID: &str = "The signature of this package is damaged or was changed.";
const UNKNOWN: &str = "This package uses a signature type that is not supported.";

fn u32le(v: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(v.get(..4)?.try_into().ok()?))
}
fn u64le(v: &[u8]) -> Option<usize> {
    usize::try_from(u64::from_le_bytes(v.get(..8)?.try_into().ok()?)).ok()
}
/// Next element of a sequence of length-prefixed elements.
fn field<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = u32le(input)? as usize;
    let bytes = &input[4..];
    let result = bytes.get(..n)?;
    *input = &bytes[n..];
    Some(result)
}
fn number(input: &mut &[u8]) -> Option<u32> {
    let n = u32le(input)?;
    *input = &input[4..];
    Some(n)
}

/// Pairs of algorithm and value, as used for digests and signatures.
fn pairs(mut input: &[u8]) -> Option<Vec<(u32, &[u8])>> {
    let mut out = Vec::new();
    while !input.is_empty() {
        let record = field(&mut input)?;
        let mut value = record.get(4..)?;
        out.push((u32le(record)?, field(&mut value)?));
        if !value.is_empty() {
            return None;
        }
    }
    Some(out)
}

/// Strongest first. Other listed types repeat the same statement.
const ALGORITHMS: [(u32, Hash, bool); 3] =
    [(0x0104, Hash::Sha512, true), (0x0103, Hash::Sha256, true), (0x0201, Hash::Sha256, false)];

#[derive(Clone, Copy, PartialEq)]
enum Hash {
    Sha1,
    Sha256,
    Sha512,
}
impl Hash {
    fn of(self, data: &[u8]) -> Vec<u8> {
        match self {
            Hash::Sha1 => sha1(data).to_vec(),
            Hash::Sha256 => sha256(data).to_vec(),
            Hash::Sha512 => sha512(data).to_vec(),
        }
    }
    /// Digest of the file parts in pieces of 1 MiB.
    fn pieces(self, sections: [&[u8]; 3]) -> Vec<u8> {
        let mut digests = Vec::new();
        let mut count = 0u32;
        for piece in sections.iter().flat_map(|s| s.chunks(1 << 20)) {
            let length = (piece.len() as u32).to_le_bytes();
            count += 1;
            if self == Hash::Sha512 {
                let mut h = Sha512::new();
                h.update(&[0xa5]);
                h.update(&length);
                h.update(piece);
                digests.extend_from_slice(&h.finalize());
            } else {
                let mut h = Sha256::new();
                h.update(&[0xa5]);
                h.update(&length);
                h.update(piece);
                digests.extend_from_slice(&h.finalize());
            }
        }
        let mut root = Vec::with_capacity(5 + digests.len());
        root.push(0x5a);
        root.extend_from_slice(&count.to_le_bytes());
        root.extend_from_slice(&digests);
        self.of(&root)
    }
}

/// Check a signature with the key of a certificate.
fn check(cert: &[u8], hash: Hash, rsa: bool, signature: &[u8], data: &[u8]) -> Result<()> {
    let digest = hash.of(data);
    let valid = match (parse_certificate(cert).ok_or(UNKNOWN)?.public_key, rsa) {
        (PublicKey::Rsa(key), true) => {
            if !(2048..=8192).contains(&key.n.bit_len()) {
                return Err(UNKNOWN);
            }
            let kind = match hash {
                Hash::Sha1 => HashAlgorithm::Sha1,
                Hash::Sha256 => HashAlgorithm::Sha256,
                Hash::Sha512 => HashAlgorithm::Sha512,
            };
            verify_pkcs1_v15(&key, signature, &digest, kind)
        }
        (PublicKey::EcdsaP256(key), false) => {
            // P-256 uses the leftmost 256 bits.
            let (r, s) = parse_ecdsa_der(signature).ok_or(INVALID)?;
            ecdsa_verify(&key, &digest[..digest.len().min(32)], &r, &s)
        }
        _ => return Err(UNKNOWN),
    };
    valid.then_some(()).ok_or(INVALID)
}

/// Exactly the SubjectPublicKeyInfo of a certificate.
fn subject_key(cert: &[u8]) -> Option<&[u8]> {
    let (tag, _, mut body) = der(&mut &cert[..])?;
    let (inner, _, mut fields) = der(&mut body)?;
    if tag != 0x30 || inner != 0x30 {
        return None;
    }
    if fields.first() == Some(&0xa0) {
        der(&mut fields)?;
    }
    for _ in 0..5 {
        der(&mut fields)?; // serial, algorithm, issuer, validity, subject
    }
    let (tag, raw, _) = der(&mut fields)?;
    (tag == 0x30).then_some(raw)
}

/// Next DER element: tag, whole encoding, content.
fn der<'a>(input: &mut &'a [u8]) -> Option<(u8, &'a [u8], &'a [u8])> {
    let tag = *input.first()?;
    let tlv = parse_tlv(input)?;
    let raw = input.get(..tlv.total_len)?;
    *input = &input[tlv.total_len..];
    Some((tag, raw, tlv.value))
}

struct Block<'a> {
    start: usize,
    v2: Option<&'a [u8]>,
    v3: Option<&'a [u8]>,
}

/// The signing block sits before the central directory at `cd`.
fn block(apk: &[u8], cd: usize) -> Result<Option<Block<'_>>> {
    let Some(tail) = cd.checked_sub(24).filter(|&t| &apk[t + 8..cd] == b"APK Sig Block 42") else {
        return Ok(None);
    };
    let read = || -> Option<Block> {
        let size = u64le(&apk[tail..])?;
        let start = cd.checked_sub(size)?.checked_sub(8)?;
        if size < 24 || u64le(&apk[start..])? != size {
            return None;
        }
        let mut block = Block { start, v2: None, v3: None };
        let mut pairs = apk.get(start + 8..tail)?;
        while !pairs.is_empty() {
            let n = u64le(pairs)?;
            let pair = pairs.get(8..)?.get(..n)?;
            let slot = match u32le(pair)? {
                V2 => Some(&mut block.v2),
                V3 => Some(&mut block.v3),
                _ => None,
            };
            if slot.is_some_and(|slot| slot.replace(&pair[4..]).is_some()) {
                return None;
            }
            pairs = &pairs[8 + n..];
        }
        Some(block)
    };
    read().map(Some).ok_or(INVALID)
}

/// Verify the only signer that applies to this Android version.
fn scheme(value: &[u8], v3: bool, has_v3: bool, sections: [&[u8]; 3]) -> Result<String> {
    let mut outer = value;
    let mut signers = field(&mut outer).ok_or(INVALID)?;
    let mut chosen = None;
    while !signers.is_empty() {
        let mut signer = field(&mut signers).ok_or(INVALID)?;
        let signed = field(&mut signer).ok_or(INVALID)?;
        let mut range = (0, u32::MAX);
        if v3 {
            range = (number(&mut signer).ok_or(INVALID)?, number(&mut signer).ok_or(INVALID)?);
        }
        if range.0 <= SDK && SDK <= range.1 && chosen.replace((signed, signer, range)).is_some() {
            return Err("Packages with several publishers are not supported.");
        }
    }
    let (signed, mut signer, range) = chosen.ok_or(INVALID)?;
    let signatures = pairs(field(&mut signer).ok_or(INVALID)?).ok_or(INVALID)?;
    let key = field(&mut signer).ok_or(INVALID)?;

    let mut inner = signed;
    let digests = pairs(field(&mut inner).ok_or(INVALID)?).ok_or(INVALID)?;
    let mut certs = field(&mut inner).ok_or(INVALID)?;
    let cert = field(&mut certs).ok_or(INVALID)?;
    if v3 && (number(&mut inner), number(&mut inner)) != (Some(range.0), Some(range.1)) {
        return Err(INVALID);
    }
    let mut attributes = field(&mut inner).ok_or(INVALID)?;
    if !digests.iter().map(|d| d.0).eq(signatures.iter().map(|s| s.0)) || subject_key(cert) != Some(key) {
        return Err(INVALID);
    }
    while !attributes.is_empty() {
        let attribute = field(&mut attributes).ok_or(INVALID)?;
        // Somebody removed the newer signature this one refers to.
        if !v3 && !has_v3 && u32le(attribute) == Some(STRIPPING) && attribute.get(4..).and_then(u32le) == Some(3) {
            return Err(INVALID);
        }
    }
    let (id, hash, rsa) = *ALGORITHMS
        .iter()
        .find(|a| signatures.iter().any(|s| s.0 == a.0))
        .ok_or(UNKNOWN)?;
    let value = |list: &[(u32, &[u8])]| list.iter().find(|p| p.0 == id).map(|p| p.1.to_vec()).unwrap_or_default();
    check(cert, hash, rsa, &value(&signatures), signed)?;
    if value(&digests) != hash.pieces(sections) {
        return Err(INVALID);
    }
    Ok(hex(&sha256(cert)))
}

fn base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for group in data.chunks(3) {
        let n = group.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - group.len()));
        for i in 0..4 {
            out.push(if i <= group.len() { TABLE[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// Sections of a manifest file as (raw bytes, attributes) with joined lines.
fn sections(data: &[u8]) -> Option<Vec<(&[u8], Vec<(String, String)>)>> {
    let mut out: Vec<(&[u8], Vec<(String, String)>)> = Vec::new();
    let mut attributes: Vec<(String, Vec<u8>)> = Vec::new();
    let (mut start, mut at) = (0, 0);
    while at < data.len() {
        let end = data[at..].iter().position(|b| *b == b'\n').map_or(data.len(), |n| at + n + 1);
        let mut line = &data[at..end];
        while let [rest @ .., b'\r' | b'\n'] = line {
            line = rest;
        }
        at = end;
        if let [b' ', more @ ..] = line {
            attributes.last_mut()?.1.extend_from_slice(more);
        } else if !line.is_empty() {
            let colon = line.windows(2).position(|w| w == b": ")?;
            attributes.push((core::str::from_utf8(&line[..colon]).ok()?.into(), line[colon + 2..].to_vec()));
        }
        if line.is_empty() || at == data.len() {
            if !attributes.is_empty() {
                let mut list = Vec::new();
                for (name, value) in attributes.drain(..) {
                    list.push((name, String::from_utf8(value).ok()?));
                }
                out.push((&data[start..at], list));
            }
            start = at;
        }
    }
    Some(out)
}

fn attribute<'a>(section: &'a [(String, String)], name: &str) -> Option<&'a str> {
    section.iter().find(|a| a.0.eq_ignore_ascii_case(name)).map(|a| a.1.as_str())
}

/// Compare the strongest digest given for some content.
fn matches(section: &[(String, String)], suffix: &str, data: &[u8]) -> bool {
    for (name, hash) in [("SHA-512", Hash::Sha512), ("SHA-256", Hash::Sha256), ("SHA1", Hash::Sha1), ("SHA-1", Hash::Sha1)] {
        if let Some(value) = attribute(section, &alloc::format!("{name}-{suffix}")) {
            return value == base64(&hash.of(data));
        }
    }
    false
}

/// The certificate and signature of a detached PKCS #7 message over `data`.
pub(crate) fn cms(message: &[u8], data: &[u8]) -> Option<Result<String>> {
    let hash = |algorithm: &[u8]| {
        Some(match der(&mut &algorithm[..])?.1 {
            b"\x06\x05\x2b\x0e\x03\x02\x1a" => Hash::Sha1,
            b"\x06\x09\x60\x86\x48\x01\x65\x03\x04\x02\x01" => Hash::Sha256,
            b"\x06\x09\x60\x86\x48\x01\x65\x03\x04\x02\x03" => Hash::Sha512,
            _ => return None,
        })
    };
    let mut content = der(&mut &message[..])?.2;
    if der(&mut content)?.1 != b"\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x07\x02" {
        return None;
    }
    let mut signed = der(&mut der(&mut content)?.2)?.2;
    der(&mut signed)?; // version
    der(&mut signed)?; // digest algorithms
    der(&mut signed)?; // content type, the content itself is detached
    let (tag, _, mut certs) = der(&mut signed)?;
    if tag != 0xa0 {
        return None;
    }
    let (mut tag, _, mut signers) = der(&mut signed)?;
    if tag == 0xa1 {
        (tag, _, signers) = der(&mut signed)?;
    }
    let mut info = der(&mut signers)?.2;
    if tag != 0x31 || !signers.is_empty() {
        return Some(Err("Packages with several publishers are not supported."));
    }
    der(&mut info)?; // version
    let mut identity = der(&mut info)?.2;
    let (issuer, serial) = (der(&mut identity)?.1, der(&mut identity)?.1);
    let digest = hash(der(&mut info)?.2)?;
    let (mut tag, mut raw, mut value) = der(&mut info)?;
    let mut statement = data.to_vec();
    if tag == 0xa0 {
        // Signed attributes name the digest and are signed in its place.
        let mut list = value;
        let mut found = false;
        while !list.is_empty() {
            let mut entry = der(&mut list)?.2;
            if der(&mut entry)?.1 == b"\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x09\x04" {
                found = !found && der(&mut der(&mut entry)?.2)?.2 == digest.of(data);
                if !found {
                    return Some(Err(INVALID));
                }
            }
        }
        if !found {
            return Some(Err(INVALID));
        }
        statement = raw.to_vec();
        statement[0] = 0x31;
        (tag, raw, value) = der(&mut info)?;
    }
    let _ = raw;
    // rsaEncryption or one of its variants, else an elliptic curve.
    let algorithm = der(&mut &value[..])?.1;
    let rsa = algorithm.starts_with(b"\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x01");
    let signature = der(&mut info)?.2;
    if tag != 0x30 {
        return None;
    }
    while !certs.is_empty() {
        let cert = der(&mut certs)?.1;
        let mut fields = der(&mut der(&mut &cert[..])?.2)?.2;
        if fields.first() == Some(&0xa0) {
            der(&mut fields)?;
        }
        let number = der(&mut fields)?.1;
        der(&mut fields)?;
        if number == serial && der(&mut fields)?.1 == issuer {
            return Some(check(cert, digest, rsa, signature, &statement).map(|_| hex(&sha256(cert))));
        }
    }
    None
}

/// The signature of apps for Android 6 and older: a signed list of digests.
fn jar(zip: &ZipReader) -> Result<String> {
    const LIMIT: usize = 16 << 20;
    let special = |name: &str| {
        let Some(file) = name.strip_prefix("META-INF/").filter(|f| !f.contains('/')) else { return false };
        let file = file.to_ascii_uppercase();
        file == "MANIFEST.MF" || file.starts_with("SIG-")
            || [".SF", ".RSA", ".DSA", ".EC"].iter().any(|end| file.ends_with(end))
    };
    let mut found = zip.entries.iter().map(|e| e.name.as_str()).filter(|n| special(n) && n.ends_with(".SF"));
    let name = found.next().ok_or("This package is not signed.")?;
    if found.next().is_some() {
        return Err("Packages with several publishers are not supported.");
    }
    let list = member(zip, name, LIMIT).ok_or(INVALID)?;
    let stem = &name[..name.len() - 2];
    let message = ["RSA", "EC"]
        .iter()
        .find_map(|end| member(zip, &alloc::format!("{stem}{end}"), 1 << 20))
        .ok_or(UNKNOWN)?;
    let signer = cms(&message, &list).ok_or(UNKNOWN)??;

    let manifest = member(zip, "META-INF/MANIFEST.MF", LIMIT).ok_or(INVALID)?;
    let head = sections(&list).ok_or(INVALID)?;
    let head = &head.first().ok_or(INVALID)?.1;
    // Written by signers of the newer schemes, whose block is gone here.
    if attribute(head, "X-Android-APK-Signed").is_some_and(|v| v.split(',').any(|n| matches!(n.trim(), "2" | "3"))) {
        return Err(INVALID);
    }
    if !matches(head, "Digest-Manifest", &manifest) {
        return Err(INVALID);
    }
    let mut files = alloc::collections::BTreeMap::new();
    for (_, section) in sections(&manifest).ok_or(INVALID)?.into_iter().skip(1) {
        let name = String::from(attribute(&section, "Name").ok_or(INVALID)?);
        if files.insert(name, section).is_some() {
            return Err(INVALID);
        }
    }
    for entry in &zip.entries {
        if entry.name.ends_with('/') && entry.uncompressed_size == 0 || special(&entry.name) {
            continue;
        }
        let section = files.get(&entry.name).ok_or(INVALID)?;
        // Refuses a second entry of the same name.
        let data = member(zip, &entry.name, 512 << 20).ok_or(INVALID)?;
        if !matches(section, "Digest", &data) {
            return Err(INVALID);
        }
    }
    Ok(signer)
}

/// Verify a package and name its publisher.
pub fn publisher(zip: &ZipReader, target: u32) -> Result<String> {
    let apk = &zip.data[..];
    // A comment of up to 64 KiB may follow the end record.
    let end = (apk.len().saturating_sub(22 + 65535)..=apk.len().saturating_sub(22))
        .rev()
        .find(|&at| {
            apk[at..].starts_with(b"PK\x05\x06")
                && u16::from_le_bytes([apk[at + 20], apk[at + 21]]) as usize == apk.len() - at - 22
        })
        .ok_or("This file is not an Android package.")?;
    let read = |at: usize| u32le(&apk[at..]).map_or(usize::MAX, |n| n as usize);
    let (size, cd) = (read(end + 12), read(end + 16));
    if cd.checked_add(size) != Some(end) {
        return Err(INVALID);
    }
    let Some(block) = block(apk, cd)?.filter(|b| b.v2.is_some() || b.v3.is_some()) else {
        if target >= BLOCK_REQUIRED {
            return Err(INVALID);
        }
        return jar(zip);
    };
    // The end record counts as if there were no signing block.
    let mut tail = apk[end..].to_vec();
    tail[16..20].copy_from_slice(&(block.start as u32).to_le_bytes());
    let parts = [&apk[..block.start], &apk[cd..end], &tail[..]];
    match (block.v2, block.v3) {
        (Some(value), v3) => scheme(value, false, v3.is_some(), parts),
        (None, Some(value)) => scheme(value, true, true, parts),
        _ => Err(INVALID),
    }
}
