//! Code signatures of bundles: who signed, and is everything unchanged?
//!
//! Checked are the pages of every architecture, the sealed files, nested code
//! and the certificates up to Apple's root. Not checked are revocation, expiry
//! and notarization, which would need Apple's servers. Layout of the data:
//! `cs_blobs.h` in Apple's open source kernel and TN2206.
use crate::below;
use alloc::{collections::BTreeSet, format, string::String, vec, vec::Vec};
use libdmg::plist::{self, Value};
use libdmg::xar::Archive;
use libdmg::{Error, Kind, Result, Volume};
use libtls::crypto::rsa::{verify_pkcs1_v15, HashAlgorithm};
use libtls::crypto::sha256::{sha256, Sha256};
use libtls::x509::{parse_certificate, PublicKey};

#[derive(Clone, Debug, PartialEq)]
pub enum Signature {
    /// Name and team from a certificate that Apple issued to a developer.
    Developer { name: String, team: String },
    /// Intact, but without a certificate or with one that is not from Apple.
    Anonymous,
    None,
    /// The reason why it cannot be judged.
    Unknown(&'static str),
    /// Something was changed after signing.
    Damaged(&'static str),
}

/// Reads from a file of the volume. An error ends the check.
pub type Read<'a> = &'a dyn Fn(usize, u64, &mut [u8]) -> Result<()>;

/// SHA-256 of the certificate "Apple Root CA".
const ROOT: [u8; 32] = [
    0xb0, 0xb1, 0x73, 0x0e, 0xcb, 0xc7, 0xff, 0x45, 0x05, 0x14, 0x2c, 0x49, 0xf1, 0x29, 0x5e, 0x6e, 0xda, 0x6b, 0xca,
    0xed, 0x7e, 0x2c, 0x68, 0xc5, 0xbe, 0x91, 0xb5, 0xa1, 0x10, 0x01, 0xf0, 0x24,
];
/// Extensions of Developer ID certificates: application, and its issuer.
const LEAF: &[u8] = b"\x06\x0a\x2a\x86\x48\x86\xf7\x63\x64\x06\x01\x0d";
/// The same for the signer of an installer package.
const INSTALLER: &[u8] = b"\x06\x0a\x2a\x86\x48\x86\xf7\x63\x64\x06\x01\x0e";
const ISSUER: &[u8] = b"\x06\x0a\x2a\x86\x48\x86\xf7\x63\x64\x06\x02\x06";

const BAD: Error = Error::Damaged("signature");
const CHANGED: Error = Error::Damaged("the program was changed after signing");
const DEPTH: u32 = 6;
/// Flag of a signature that the linker made.
const LINKER: u32 = 0x2_0000;

fn be32(data: &[u8], at: usize) -> Result<u32> {
    let bytes = data.get(at..).and_then(|d| d.get(..4)).ok_or(BAD)?;
    Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}
fn le32(data: &[u8], at: usize) -> Result<u32> {
    be32(data, at).map(u32::swap_bytes)
}
fn part(data: &[u8], at: usize, len: usize) -> Result<&[u8]> {
    data.get(at..).and_then(|d| d.get(..len)).ok_or(BAD)
}

/// Next element: tag, whole element and content. Apple writes the outer
/// elements without a length and closes them with two zero bytes.
fn der<'a>(input: &mut &'a [u8]) -> Option<(u8, &'a [u8], &'a [u8])> {
    element(input, 0)
}

fn element<'a>(input: &mut &'a [u8], depth: u32) -> Option<(u8, &'a [u8], &'a [u8])> {
    let data = *input;
    let first = *data.get(1)? as usize;
    if first == 128 {
        // Only constructed elements, and only as deep as a message needs.
        if data[0] & 0x20 == 0 || depth > 8 {
            return None;
        }
        let mut rest = &data[2..];
        while !rest.starts_with(&[0, 0]) {
            element(&mut rest, depth + 1)?;
        }
        let end = data.len() - rest.len();
        *input = &rest[2..];
        return Some((data[0], &data[..end + 2], &data[2..end]));
    }
    let (head, len) = if first < 128 {
        (2, first)
    } else {
        let n = first - 128;
        if n > 4 {
            return None;
        }
        (2 + n, data.get(2..2 + n)?.iter().fold(0, |v, b| v << 8 | *b as usize))
    };
    let whole = data.get(..head.checked_add(len)?)?;
    *input = &data[whole.len()..];
    Some((whole[0], whole, &whole[head..]))
}

pub fn check(volume: &Volume, app: usize, read: Read) -> Result<Signature> {
    match (Check { volume, read }).code(app, None, 0) {
        Ok(signer) => Ok(signer),
        Err(Error::Damaged(why)) => Ok(Signature::Damaged(why)),
        Err(Error::Unsupported(why)) => Ok(Signature::Unknown(why)),
        Err(other) => Err(other),
    }
}

/// The signature of an installer package. Its table names the checksums of all
/// parts, which are compared when they are read.
pub fn package(archive: &Archive) -> Signature {
    let Some((method, value, certificates)) = &archive.signature else { return Signature::None };
    let hash = match method.as_str() {
        "sha1" => HashAlgorithm::Sha1,
        "sha256" => HashAlgorithm::Sha256,
        "sha512" => HashAlgorithm::Sha512,
        _ => return Signature::Unknown("the method of the signature"),
    };
    let Some(certs) = certificates.iter().map(|c| Certificate::parse(c)).collect::<Option<Vec<_>>>() else {
        return Signature::Damaged("signature");
    };
    match certs.first() {
        Some(leaf) if leaf.signed(&archive.table, value, hash) => developer(leaf, &certs, INSTALLER).unwrap_or(Signature::Anonymous),
        _ => Signature::Damaged("the package was changed after signing"),
    }
}

struct Check<'a> {
    volume: &'a Volume,
    read: Read<'a>,
}

/// The hashes of a requirement that is nothing but a list of them, as nested
/// code without a developer has it: `cdhash H"…" or cdhash H"…"`.
fn listed(requirement: &str) -> Vec<[u8; 20]> {
    let one = |part: &str| {
        let digits = part.strip_prefix("cdhash H\"")?.strip_suffix('"')?.as_bytes();
        let digit = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
        let mut hash = [0; 20];
        if digits.len() != 40 {
            return None;
        }
        for (byte, pair) in hash.iter_mut().zip(digits.chunks(2)) {
            *byte = digit(pair[0])? << 4 | digit(pair[1])?;
        }
        Some(hash)
    };
    requirement.split(" or ").map(one).collect::<Option<_>>().unwrap_or_default()
}

/// What a nested item must match.
struct Expected<'a> {
    hash: &'a [u8],
    /// The hashes of all architectures, where the seal lists them.
    listed: Vec<[u8; 20]>,
    signer: &'a Signature,
}

/// A bundle on disk: folder that the seal covers, description and program.
struct Layout {
    root: usize,
    info: usize,
    program: usize,
}

impl Check<'_> {
    fn content(&self, node: usize, limit: u64) -> Result<Vec<u8>> {
        let size = self.volume.nodes[node].size;
        if size > limit {
            return Err(Error::Unsupported("a signed file is too large"));
        }
        let mut data = vec![0; size as usize];
        (self.read)(node, 0, &mut data)?;
        Ok(data)
    }

    fn file_hash(&self, node: usize) -> Result<[u8; 32]> {
        let size = self.volume.nodes[node].size;
        let mut buf = vec![0; size.min(1 << 20) as usize];
        let (mut hash, mut at) = (Sha256::new(), 0);
        while at < size {
            let n = (size - at).min(1 << 20) as usize;
            (self.read)(node, at, &mut buf[..n])?;
            hash.update(&buf[..n]);
            at += n as u64;
        }
        Ok(hash.finalize())
    }

    fn layout(&self, folder: usize) -> Result<Layout> {
        const NONE: Error = Error::Unsupported("nested code of an unknown kind");
        let find = |at, path: &str| below(self.volume, at, path);
        let (root, info, programs) = if let Some(root) = find(folder, "Contents") {
            (root, find(root, "Info.plist"), find(root, "MacOS"))
        } else {
            let root = match find(folder, "Versions") {
                Some(versions) => {
                    let link = find(versions, "Current").ok_or(NONE)?;
                    let name = self.content(link, 255)?;
                    find(versions, core::str::from_utf8(&name).map_err(|_| BAD)?).ok_or(BAD)?
                }
                None => folder,
            };
            (root, find(root, "Resources/Info.plist").or_else(|| find(root, "Info.plist")), Some(root))
        };
        let info = info.ok_or(NONE)?;
        let name = plist::parse(&self.content(info, 4 << 20)?)?;
        let name = name.get("CFBundleExecutable").and_then(Value::text).filter(|n| !n.is_empty()).map(String::from);
        let own = &self.volume.nodes[folder].name;
        let name = name.unwrap_or_else(|| own.rsplit_once('.').map_or(own.as_str(), |(stem, _)| stem).into());
        let program = programs.and_then(|p| self.volume.child(p, &name)).ok_or(NONE)?;
        if self.volume.nodes[program].kind != Kind::File {
            return Err(NONE);
        }
        Ok(Layout { root, info, program })
    }

    /// Checks a bundle or a single file and everything inside.
    fn code(&self, node: usize, expected: Option<Expected>, depth: u32) -> Result<Signature> {
        if depth > DEPTH {
            return Err(Error::Unsupported("code nested too deeply"));
        }
        let layout = match self.volume.nodes[node].kind {
            Kind::Folder => Some(self.layout(node)?),
            Kind::File => None,
            Kind::Link => return Err(BAD),
        };
        let program = layout.as_ref().map_or(node, |l| l.program);
        let seal = layout.as_ref().and_then(|l| below(self.volume, l.root, "_CodeSignature/CodeResources"));
        let seal = seal.map(|n| self.content(n, 64 << 20)).transpose()?;
        let info = layout.as_ref().map(|l| self.content(l.info, 4 << 20)).transpose()?;

        let size = self.volume.nodes[program].size;
        let mut head = vec![0; size.min(4096) as usize];
        (self.read)(program, 0, &mut head)?;
        let mut parts = Vec::new();
        match libmacho::slices_in(&head, size) {
            Ok(slices) => for s in &slices {
                parts.push(self.slice(program, s.offset, s.size, info.as_deref(), seal.as_deref())?);
            },
            Err(_) if layout.is_none() && !self.volume.nodes[program].signature.is_empty() => parts.push(self.beside(program)?),
            Err(_) => return Err(Error::Unsupported("nested code without a signature")),
        }
        // Without any signature it is a program that nobody signed. A bundle that
        // was signed, or code inside one, does not become that by losing it.
        if expected.is_none() && seal.is_none() && parts.iter().all(Option::is_none) {
            return Ok(Signature::None);
        }
        let mut signer: Option<Signature> = None;
        for part in parts {
            let Some((hash, found)) = part else {
                return Err(Error::Damaged("a part of the program is not signed"));
            };
            // The seal names one architecture. The others are in its list or
            // need the same signer.
            if let Some(e) = &expected {
                let same = matches!((&found, e.signer), (Signature::Developer { team: a, .. }, Signature::Developer { team: b, .. }) if a == b);
                if hash != e.hash && !e.listed.contains(&hash) && !same {
                    return Err(Error::Damaged("nested code was replaced"));
                }
            }
            if signer.as_ref().is_some_and(|s| *s != found) {
                return Err(Error::Damaged("the architectures have different signers"));
            }
            signer = Some(found);
        }
        let signer = signer.ok_or(BAD)?;
        if let Some(layout) = layout {
            let seal = seal.ok_or(Error::Damaged("the list of signed files is missing"))?;
            self.files(&layout, &plist::parse(&seal)?, &signer, depth)?;
            // Beside `Contents` nothing is sealed, so nothing may be there.
            if depth == 0 && self.volume.nodes[node].children.iter().any(|&n| n != layout.root) {
                return Err(Error::Damaged("a file outside the signed part"));
            }
        }
        Ok(signer)
    }

    /// One architecture. Returns the hash that identifies it and its signer.
    fn slice(&self, file: usize, start: u64, size: u64, info: Option<&[u8]>, seal: Option<&[u8]>) -> Result<Option<([u8; 20], Signature)>> {
        let read = |at: u64, len: usize| -> Result<Vec<u8>> {
            if at.checked_add(len as u64).is_none_or(|end| end > size) {
                return Err(BAD);
            }
            let mut data = vec![0; len];
            (self.read)(file, start + at, &mut data)?;
            Ok(data)
        };
        let head = read(0, 32)?;
        if le32(&head, 0)? != 0xfeed_facf {
            return Err(Error::Unsupported("a program for an old processor"));
        }
        let commands = le32(&head, 20)? as usize;
        if commands > 1 << 20 {
            return Err(BAD);
        }
        let commands = read(32, commands)?;
        let (mut at, mut place) = (0, None);
        for _ in 0..le32(&head, 16)? {
            let len = le32(&commands, at + 4)? as usize;
            if len < 8 {
                return Err(BAD);
            }
            if le32(&commands, at)? == 0x1d {
                place = Some((le32(&commands, at + 8)? as u64, le32(&commands, at + 12)? as usize));
            }
            at += len;
        }
        let Some((place, len)) = place else { return Ok(None) };
        if len > 32 << 20 {
            return Err(BAD);
        }
        let blob = read(place, len)?;
        if be32(&blob, 0)? != 0xfade_0cc0 {
            return Err(BAD);
        }
        let mut items = Vec::new();
        for i in 0..be32(&blob, 8)?.min(64) as usize {
            let at = be32(&blob, 16 + i * 8)? as usize;
            let len = be32(&blob, at.checked_add(4).ok_or(BAD)?)? as usize;
            items.push((be32(&blob, 12 + i * 8)?, part(&blob, at, len)?));
        }
        // The linker for Apple Silicon marks every program, since the processor
        // of a Mac asks for it. That covers the code but not the bundle.
        let first = items.iter().find(|i| i.0 == 0).map(|i| i.1).ok_or(BAD)?;
        if info.is_some() && be32(first, 12)? & LINKER != 0 && !items.iter().any(|i| i.0 == 0x10000 && i.1.len() > 8) {
            self.judge(file, start, place, &items, None, None)?;
            return Ok(None);
        }
        self.judge(file, start, place, &items, info, seal).map(Some)
    }

    /// A file that is no program has the parts of its signature in attributes.
    fn beside(&self, file: usize) -> Result<Option<([u8; 20], Signature)>> {
        let node = &self.volume.nodes[file];
        let (mut items, mut message, mut other) = (Vec::new(), None, 0x1000);
        for (name, data) in &node.signature {
            // Names of further directories vary, so the content decides.
            match be32(data, 0) {
                _ if name == "com.apple.cs.CodeSignature" => {
                    let mut whole = vec![0; 8];
                    whole.extend_from_slice(data);
                    message = Some(whole);
                }
                Ok(0xfade_0c02) if name == "com.apple.cs.CodeDirectory" => items.push((0, &data[..])),
                Ok(0xfade_0c02) => {
                    items.push((other, &data[..]));
                    other += 1;
                }
                Ok(0xfade_0c01) => items.push((2, &data[..])),
                Ok(0xfade_7171) => items.push((5, &data[..])),
                Ok(0xfade_7172) => items.push((7, &data[..])),
                _ => return Err(BAD),
            }
        }
        if items.is_empty() {
            return Ok(None);
        }
        items.extend(message.as_deref().map(|m| (0x10000, m)));
        self.judge(file, 0, node.size, &items, None, None).map(Some)
    }

    /// Checks `place` bytes from `start` and the parts of the signature by their numbers.
    fn judge(&self, file: usize, start: u64, place: u64, items: &[(u32, &[u8])], info: Option<&[u8]>, seal: Option<&[u8]>) -> Result<([u8; 20], Signature)> {
        let item = |kind: u32| items.iter().find(|i| i.0 == kind).map(|i| i.1);
        let first = item(0).ok_or(BAD)?;
        // SHA-256 is type 2. Older programs have it as an alternative.
        let strong = |d: &[u8]| d.get(37) == Some(&2);
        let directory = items.iter().filter(|i| i.0 == 0 || i.0 & !0xf == 0x1000).map(|i| i.1).find(|d| strong(d))
            .ok_or(Error::Unsupported("an old signature with SHA-1 only"))?;
        if be32(directory, 0)? != 0xfade_0c02 || directory.get(36) != Some(&32) {
            return Err(BAD);
        }
        let version = be32(directory, 8)?;
        let (hashes, special, pages) =
            (be32(directory, 16)? as usize, be32(directory, 24)? as usize, be32(directory, 28)? as usize);
        let mut limit = be32(directory, 32)? as u64;
        if version >= 0x20300 {
            let long = (be32(directory, 56)? as u64) << 32 | be32(directory, 60)? as u64;
            limit = if long != 0 { long } else { limit };
        }
        let shift = *directory.get(39).ok_or(BAD)?;
        // Without a page size one hash covers everything.
        let expected = if shift == 0 { (limit != 0) as u64 } else { limit.div_ceil(1u64.checked_shl(shift as u32).ok_or(BAD)?) };
        if limit != place || !matches!(shift, 0 | 12..=16) || expected != pages as u64 {
            return Err(CHANGED);
        }
        let wanted = part(directory, hashes, pages.checked_mul(32).ok_or(BAD)?)?;
        let mut buf = vec![0; limit.min(1 << 20) as usize];
        let (mut at, mut wanted, mut whole) = (0, wanted.chunks_exact(32), Sha256::new());
        while at < limit {
            let n = (limit - at).min(1 << 20) as usize;
            (self.read)(file, start + at, &mut buf[..n])?;
            at += n as u64;
            if shift == 0 {
                whole.update(&buf[..n]);
                continue;
            }
            for page in buf[..n].chunks(1 << shift) {
                if wanted.next() != Some(&sha256(page)[..]) {
                    return Err(CHANGED);
                }
            }
        }
        if shift == 0 && limit != 0 && wanted.next() != Some(&whole.finalize()[..]) {
            return Err(CHANGED);
        }
        // Special slots count backwards from the hashes of the pages.
        let slot = |n: usize| -> Option<&[u8]> {
            if n > special {
                return None;
            }
            directory.get(hashes.checked_sub(n * 32)?..)?.get(..32).filter(|h| h.iter().any(|b| *b != 0))
        };
        for (n, data, why) in [
            (1, info, "Info.plist was changed after signing"),
            (2, item(2), "signature"),
            (3, seal, "the list of signed files was changed"),
            (5, item(5), "the entitlements were changed"),
            (7, item(7), "the entitlements were changed"),
        ] {
            if data.is_some_and(|data| slot(n) != Some(&sha256(data)[..])) {
                return Err(Error::Damaged(why));
            }
        }
        let hash = sha256(directory);
        let signer = match item(0x10000).and_then(|b| b.get(8..)).filter(|b| !b.is_empty()) {
            Some(message) => cms(message, first, (!strong(first)).then_some(&hash[..])).ok_or(BAD)??,
            None => Signature::Anonymous,
        };
        let mut short = [0; 20];
        short.copy_from_slice(&hash[..20]);
        Ok((short, signer))
    }

    /// Compares the sealed files with the bundle, in both directions.
    fn files(&self, layout: &Layout, seal: &Value, signer: &Signature, depth: u32) -> Result<()> {
        const MISSING: Error = Error::Damaged("a signed file is missing");
        const FILE: Error = Error::Damaged("a file was changed after signing");
        let Some(Value::Dict(list)) = seal.get("files2") else {
            return Err(Error::Unsupported("an old list of signed files"));
        };
        let mut known = BTreeSet::from([layout.program, layout.info]);
        for (path, entry) in list {
            let optional = matches!(entry.get("optional"), Some(Value::Bool(true)));
            let Some(node) = below(self.volume, layout.root, path) else {
                if optional { continue } else { return Err(MISSING) }
            };
            known.insert(node);
            let kind = self.volume.nodes[node].kind;
            if let Some(target) = entry.get("symlink").and_then(Value::text) {
                if kind != Kind::Link || self.content(node, 4096)? != target.as_bytes() {
                    return Err(FILE);
                }
            } else if let Some(hash) = entry.get("cdhash").and_then(Value::data) {
                let listed = entry.get("requirement").and_then(Value::text).map_or(Vec::new(), listed);
                self.code(node, Some(Expected { hash, listed, signer }), depth + 1)?;
            } else if let Some(hash) = entry.get("hash2").and_then(Value::data) {
                if kind != Kind::File || self.file_hash(node)? != hash {
                    return Err(FILE);
                }
            } else {
                return Err(Error::Unsupported("an unknown entry in the list of signed files"));
            }
        }
        // Folders that are nested code have been checked as a whole.
        let mut open = vec![(layout.root, String::new())];
        while let Some((folder, path)) = open.pop() {
            for &n in &self.volume.nodes[folder].children {
                let name = &self.volume.nodes[n].name;
                let path = if path.is_empty() { name.clone() } else { format!("{path}/{name}") };
                // The files that the usual rules leave out.
                if known.contains(&n) || path == "_CodeSignature" || path == "PkgInfo" || name == ".DS_Store"
                    || name == "locversion.plist" && path.contains(".lproj/")
                {
                    continue;
                }
                // The ticket of Apple's notary, which is attached to the signed bundle.
                if path == "CodeResources" && self.volume.nodes[n].kind == Kind::File {
                    continue;
                }
                if self.volume.nodes[n].kind != Kind::Folder {
                    return Err(Error::Damaged("a file was added after signing"));
                }
                open.push((n, path));
            }
        }
        Ok(())
    }
}

/// The signer of a detached CMS message over `data`. `other` is the hash of the
/// directory that was used instead of `data` and must be named as well.
fn cms(message: &[u8], data: &[u8], other: Option<&[u8]>) -> Option<Result<Signature>> {
    let algorithm = |mut value: &[u8]| {
        Some(match der(&mut value)?.1 {
            b"\x06\x05\x2b\x0e\x03\x02\x1a" => HashAlgorithm::Sha1,
            b"\x06\x09\x60\x86\x48\x01\x65\x03\x04\x02\x01" => HashAlgorithm::Sha256,
            b"\x06\x09\x60\x86\x48\x01\x65\x03\x04\x02\x02" => HashAlgorithm::Sha384,
            b"\x06\x09\x60\x86\x48\x01\x65\x03\x04\x02\x03" => HashAlgorithm::Sha512,
            _ => return None,
        })
    };
    let mut content = der(&mut &message[..])?.2;
    if der(&mut content)?.1 != b"\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x07\x02" {
        return None;
    }
    let mut signed = der(&mut der(&mut content)?.2)?.2;
    for _ in 0..3 {
        der(&mut signed)?; // version, digest algorithms, detached content
    }
    let (tag, _, mut list) = der(&mut signed)?;
    if tag != 0xa0 {
        return None;
    }
    let mut certs = Vec::new();
    while !list.is_empty() {
        certs.push(Certificate::parse(der(&mut list)?.1)?);
    }
    let (mut tag, _, mut signers) = der(&mut signed)?;
    if tag == 0xa1 {
        (tag, _, signers) = der(&mut signed)?;
    }
    let mut info = der(&mut signers)?.2;
    if tag != 0x31 || !signers.is_empty() {
        return None;
    }
    der(&mut info)?;
    let mut identity = der(&mut info)?.2;
    let (issuer, serial) = (der(&mut identity)?.1, der(&mut identity)?.1);
    let digest = algorithm(der(&mut info)?.2)?;
    let (tag, attributes, mut list) = der(&mut info)?;
    if tag != 0xa0 {
        return None;
    }
    let (mut matched, mut named) = (false, other.is_none());
    while !list.is_empty() {
        let mut entry = der(&mut list)?.2;
        let kind = der(&mut entry)?.1;
        let mut values = der(&mut entry)?.2;
        if kind == b"\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x09\x04" {
            if matched || der(&mut values)?.2 != digest.hash(data) {
                return Some(Err(CHANGED));
            }
            matched = true;
        } else if kind == b"\x06\x09\x2a\x86\x48\x86\xf7\x63\x64\x09\x02" {
            // Hashes of all directories, each with its algorithm.
            while !values.is_empty() {
                let mut pair = der(&mut values)?.2;
                der(&mut pair)?;
                named |= Some(der(&mut pair)?.2) == other;
            }
        }
    }
    if !matched || !named {
        return Some(Err(CHANGED));
    }
    // The attributes are signed as a SET, not with the tag of their place.
    let mut statement = attributes.to_vec();
    statement[0] = 0x31;
    der(&mut info)?; // signature algorithm
    let signature = der(&mut info)?.2;
    let leaf = certs.iter().find(|c| c.serial == serial && c.issuer == issuer)?;
    if !leaf.signed(&statement, signature, digest) {
        return Some(Err(CHANGED));
    }
    Some(Ok(developer(leaf, &certs, LEAF).unwrap_or(Signature::Anonymous)))
}

struct Certificate<'a> {
    whole: &'a [u8],
    body: &'a [u8],
    serial: &'a [u8],
    issuer: &'a [u8],
    subject: &'a [u8],
    algorithm: &'a [u8],
    signature: &'a [u8],
}

impl<'a> Certificate<'a> {
    fn parse(whole: &'a [u8]) -> Option<Self> {
        let mut outer = der(&mut &whole[..])?.2;
        let (_, body, mut fields) = der(&mut outer)?;
        let algorithm = der(&mut der(&mut outer)?.2)?.1;
        let signature = der(&mut outer)?.2.get(1..)?;
        if fields.first() == Some(&0xa0) {
            der(&mut fields)?;
        }
        let serial = der(&mut fields)?.1;
        der(&mut fields)?;
        let issuer = der(&mut fields)?.1;
        der(&mut fields)?;
        let subject = der(&mut fields)?.1;
        Some(Certificate { whole, body, serial, issuer, subject, algorithm, signature })
    }

    fn signed(&self, data: &[u8], signature: &[u8], hash: HashAlgorithm) -> bool {
        match parse_certificate(self.whole).map(|c| c.public_key) {
            Some(PublicKey::Rsa(key)) if (2048..=4096).contains(&key.n.bit_len()) => {
                verify_pkcs1_v15(&key, signature, &hash.hash(data), hash)
            }
            _ => false,
        }
    }

    fn issued(&self, other: &Certificate) -> bool {
        let hash = match other.algorithm {
            b"\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x01\x0b" => HashAlgorithm::Sha256,
            b"\x06\x09\x2a\x86\x48\x86\xf7\x0d\x01\x01\x0c" => HashAlgorithm::Sha384,
            _ => return false,
        };
        self.subject == other.issuer && self.signed(other.body, other.signature, hash)
    }

    fn has(&self, extension: &[u8]) -> bool {
        self.body.windows(extension.len()).any(|w| w == extension)
    }

    /// Text of a field of the subject, by the last byte of its identifier.
    fn field(&self, id: u8) -> Option<String> {
        let mut list = der(&mut &self.subject[..])?.2;
        while !list.is_empty() {
            let mut pair = der(&mut der(&mut list)?.2)?.2;
            if der(&mut pair)?.1 == [6, 3, 0x55, 4, id] {
                return Some(String::from_utf8_lossy(der(&mut pair)?.2).chars().filter(|c| !c.is_control()).take(80).collect());
            }
        }
        None
    }
}

/// `None` unless Apple's root issued the certificate for this purpose.
fn developer(leaf: &Certificate, certs: &[Certificate], purpose: &[u8]) -> Option<Signature> {
    let issuer = certs.iter().find(|c| c.has(ISSUER) && c.issued(leaf))?;
    let root = certs.iter().find(|c| sha256(c.whole) == ROOT)?;
    if !leaf.has(purpose) || !root.issued(issuer) {
        return None;
    }
    // Organisation and organisational unit.
    Some(Signature::Developer { name: leaf.field(10)?, team: leaf.field(11)? })
}

#[cfg(test)]
mod tests {
    use super::listed;
    use alloc::{format, string::String};

    #[test]
    fn only_a_plain_list_of_hashes_counts() {
        let (a, b) = ("48aeb6476766f03ff3694e1aa914f3dfc0788e0b", "4F5489eefa3b899d967d916ef6d323c463dc3730");
        let two = listed(&format!("cdhash H\"{a}\" or cdhash H\"{b}\""));
        assert_eq!((two.len(), two[0][0], two[1][0], two[1][19]), (2, 0x48, 0x4f, 0x30));
        assert_eq!(listed(&format!("cdhash H\"{a}\"")).len(), 1);
        for other in [
            String::new(),
            format!("cdhash H\"{a}\" and cdhash H\"{b}\""),
            format!("! cdhash H\"{a}\""),
            format!("cdhash H\"{a}\" or anchor apple"),
            format!("identifier x and (cdhash H\"{a}\" or cdhash H\"{b}\")"),
            format!("cdhash H\"{}\"", &a[2..]),
            format!("cdhash H\"{}zz\"", &a[2..]),
        ] {
            assert!(listed(&other).is_empty(), "{other}");
        }
    }
}
