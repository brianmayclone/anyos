// SPDX-License-Identifier: MIT
//! Signature catalogs (CAT) of driver packages: a signed list of file hashes.
//! Trusted are the certificates that Microsoft issues for tested and attested
//! drivers. There is no check of dates or of withdrawn certificates.
use alloc::{string::String, vec::Vec};

/// Hash and signature functions of the caller
pub trait Crypto {
    fn sha1(data: &[u8]) -> [u8; 20];
    fn sha256(data: &[u8]) -> [u8; 32];
    /// RSA, PKCS #1 v1.5 with SHA-256. Numbers are big endian.
    fn rsa(modulus: &[u8], exponent: &[u8], signature: &[u8], hash: &[u8; 32]) -> bool;
}

/// Microsoft Root Certificate Authority 2010
const ROOT: &[u8] = include_bytes!("microsoft-root-2010.crt");

const SIGNED_DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 7, 2];
const TRUST_LIST: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 10, 1];
const SHA256: &[u8] = &[0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, 1];
const SHA256_RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 11];
const CONTENT_TYPE: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 9, 3];
const MESSAGE_DIGEST: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 9, 4];
const EXTENDED_KEY_USAGE: &[u8] = &[0x55, 0x1d, 0x25];
const BASIC_CONSTRAINTS: &[u8] = &[0x55, 0x1d, 0x13];
/// Windows hardware driver verification. Attested drivers have a longer one.
const DRIVER_USAGE: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 10, 3, 5];

#[derive(Clone, Copy)]
struct Item<'a> {
    tag: u8,
    body: &'a [u8],
    /// With tag and length
    whole: &'a [u8],
}
/// Elements one after the other. Ends at the first damaged one.
#[derive(Clone)]
struct Items<'a>(&'a [u8]);
impl<'a> Iterator for Items<'a> {
    type Item = Item<'a>;
    fn next(&mut self) -> Option<Item<'a>> {
        let (tag, first) = (*self.0.first()?, *self.0.get(1)? as usize);
        let (head, len) = match first {
            0..=0x7f => (2, first),
            0x81..=0x84 => {
                let n = first & 0x7f;
                let bytes = self.0.get(2..2 + n)?;
                (2 + n, bytes.iter().fold(0usize, |v, b| v << 8 | *b as usize))
            }
            _ => return None,
        };
        let whole = self.0.get(..head.checked_add(len)?)?;
        self.0 = &self.0[whole.len()..];
        Some(Item { tag, body: &whole[head..], whole })
    }
}
impl<'a> Item<'a> {
    fn items(&self) -> Items<'a> {
        Items(self.body)
    }
    fn is(&self, tag: u8) -> Option<Self> {
        (self.tag == tag).then_some(*self)
    }
}

struct Certificate<'a> {
    signed: &'a [u8],
    serial: &'a [u8],
    issuer: &'a [u8],
    subject: &'a [u8],
    modulus: &'a [u8],
    exponent: &'a [u8],
    signature: &'a [u8],
    authority: bool,
    drivers: bool,
}
fn certificate(item: Item<'_>) -> Option<Certificate<'_>> {
    let mut parts = item.is(0x30)?.items();
    let (body, algorithm, signature) = (parts.next()?, parts.next()?, parts.next()?.is(3)?);
    if algorithm.items().next()?.body != SHA256_RSA || signature.body.first() != Some(&0) {
        return None;
    }
    let mut fields = body.items();
    fields.next()?.is(0xa0)?; // version
    let serial = fields.next()?.is(2)?;
    let _algorithm = fields.next()?;
    let issuer = fields.next()?;
    let _validity = fields.next()?;
    let subject = fields.next()?;
    let key = fields.next()?.items().nth(1)?.is(3)?;
    let key = Items(key.body.get(1..)?).next()?.is(0x30)?;
    let (modulus, exponent) = (key.items().next()?.is(2)?, key.items().nth(1)?.is(2)?);
    let (mut authority, mut drivers) = (false, false);
    for list in fields.filter(|f| f.tag == 0xa3).flat_map(|f| f.items()) {
        for extension in list.items() {
            let id = extension.items().next()?.body;
            let value = Items(extension.items().last()?.is(4)?.body).next()?;
            if id == BASIC_CONSTRAINTS {
                authority = value.items().next().is_some_and(|b| b.tag == 1 && b.body == [0xff]);
            } else if id == EXTENDED_KEY_USAGE {
                drivers = value.items().any(|u| u.body.starts_with(DRIVER_USAGE));
            }
        }
    }
    Some(Certificate {
        signed: body.whole,
        serial: serial.body,
        issuer: issuer.whole,
        subject: subject.whole,
        modulus: trim(modulus.body),
        exponent: trim(exponent.body),
        signature: &signature.body[1..],
        authority,
        drivers,
    })
}
fn trim(number: &[u8]) -> &[u8] {
    let zeros = number.iter().take_while(|b| **b == 0).count();
    &number[zeros..]
}
impl Certificate<'_> {
    fn signed_by<C: Crypto>(&self, other: &Certificate) -> bool {
        self.issuer == other.subject
            && other.authority
            && C::rsa(other.modulus, other.exponent, self.signature, &C::sha256(self.signed))
    }
}

/// Hashes of the files that a trusted signature covers
pub struct Catalog(Vec<Vec<u8>>);

impl Catalog {
    /// `None` if the list is damaged or nobody trusted signed it
    pub fn verify<C: Crypto>(bytes: &[u8]) -> Option<Self> {
        let mut outer = Items(bytes).next()?.is(0x30)?.items();
        if outer.next()?.body != SIGNED_DATA {
            return None;
        }
        let mut parts = outer.next()?.is(0xa0)?.items().next()?.is(0x30)?.items();
        let _version = parts.next()?;
        let _digests = parts.next()?;
        let mut content = parts.next()?.is(0x30)?.items();
        if content.next()?.body != TRUST_LIST {
            return None;
        }
        let list = content.next()?.is(0xa0)?.items().next()?.is(0x30)?;
        let certificates = parts.next()?.is(0xa0)?;
        let signer = parts.last()?.is(0x31)?.items().next()?.is(0x30)?;

        let mut fields = signer.items();
        let _version = fields.next()?;
        let name = fields.next()?.is(0x30)?;
        let (issuer, serial) = (name.items().next()?, name.items().nth(1)?);
        if fields.next()?.items().next()?.body != SHA256 {
            return None;
        }
        let attributes = fields.next()?.is(0xa0)?;
        let _algorithm = fields.next()?;
        let signature = fields.next()?.is(4)?;
        let attribute = |id: &[u8]| {
            let found = attributes.items().find(|a| a.items().next().is_some_and(|i| i.body == id));
            found.and_then(|a| a.items().nth(1)?.items().next())
        };
        if attribute(CONTENT_TYPE)?.body != TRUST_LIST
            || attribute(MESSAGE_DIGEST)?.body != C::sha256(list.body)
        {
            return None;
        }
        // The signature covers the attributes as a plain set.
        let mut set = attributes.whole.to_vec();
        set[0] = 0x31;

        let all: Vec<_> = certificates.items().filter_map(certificate).collect();
        let leaf = all.iter().find(|c| c.issuer == issuer.whole && c.serial == serial.body)?;
        let root = certificate(Items(ROOT).next()?)?;
        let trusted = leaf.drivers
            && C::rsa(leaf.modulus, leaf.exponent, signature.body, &C::sha256(&set))
            && all.iter().any(|c| leaf.signed_by::<C>(c) && c.signed_by::<C>(&root));
        if !trusted {
            return None;
        }
        // Entries stand in the one sequence whose members start with a name.
        let mut hashes = Vec::new();
        for entries in list.items().filter(|i| i.tag == 0x30) {
            for entry in entries.items().filter(|e| e.tag == 0x30) {
                if let Some(name) = entry.items().next().and_then(|n| n.is(4)) {
                    hashes.push(plain(name.body));
                }
            }
        }
        Some(Self(hashes))
    }
    /// The list names this file, unchanged.
    pub fn covers<C: Crypto>(&self, file: &[u8]) -> bool {
        let parts = program_parts(file).or_else(|| cabinet_parts(file)).unwrap_or_else(|| alloc::vec![file]);
        // Program files leave out their checksum, so the parts are joined.
        let joined = parts.concat();
        // Each hash is made once: graphics packages have hundreds of entries and
        // files of a hundred megabytes.
        let has = |hash: &[u8]| self.0.iter().any(|h| h[..] == *hash);
        let used = |length: usize| self.0.iter().any(|h| h.len() == length);
        used(32) && has(&C::sha256(&joined)) || used(20) && has(&C::sha1(&joined))
    }
}
/// Old lists write the hash as text in 16-bit characters.
fn plain(name: &[u8]) -> Vec<u8> {
    if name.len() <= 32 {
        return name.to_vec();
    }
    let text: String = name.iter().step_by(2).map(|b| *b as char).collect();
    let digits = text.trim_end_matches('\0').as_bytes();
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    digits.chunks_exact(2).filter_map(|p| Some(hex(p[0])? << 4 | hex(p[1])?)).collect()
}
/// What the hash of an archive with a signature of its own covers. The signature
/// stands at the end, and its place in a field behind the head. Neither these
/// nor two fields that a later change may fill count.
fn cabinet_parts(file: &[u8]) -> Option<Vec<&[u8]>> {
    const RESERVED: [u8; 4] = [20, 0, 0, 0];
    let u32_at = |at: usize| Some(u32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?) as usize);
    let marked = file.get(..4)? == b"MSCF" && file.get(30)? & 4 != 0 && file.get(36..40)? == RESERVED;
    let (start, length) = (u32_at(44)?, u32_at(48)?);
    if !marked || start < 60 || start.checked_add(length)? != file.len() {
        return None;
    }
    Some(alloc::vec![&file[..4], &file[8..34], &file[56..start]])
}
/// What the hash of a program file covers: all but its checksum, the entry
/// of the embedded signature, and that signature
fn program_parts(file: &[u8]) -> Option<Vec<&[u8]>> {
    let u32_at = |at: usize| {
        let bytes = file.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
    };
    let pe = u32_at(60)?;
    if !file.starts_with(b"MZ") || file.get(pe..pe.checked_add(4)?)? != b"PE\0\0" {
        return None;
    }
    let optional = pe + 24;
    let directory = match file.get(optional..optional + 2)? {
        [0x0b, 2] => optional + 112,
        [0x0b, 1] => optional + 96,
        _ => return None,
    } + 4 * 8;
    let (checksum, start, size) = (optional + 64, u32_at(directory)?, u32_at(directory + 4)?);
    let end = if size == 0 { file.len() } else { start };
    if size != 0 && start.checked_add(size)? != file.len() {
        return None;
    }
    Some(alloc::vec![
        file.get(..checksum)?,
        file.get(checksum + 4..directory)?,
        file.get(directory + 8..end)?,
    ])
}
