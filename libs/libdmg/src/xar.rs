//! The archive around an installer package (`xar`). Format: the open source
//! project of the same name. Contents are only given out with a checksum that
//! has been compared.
use crate::codec::{bzip2, zlib};
use crate::read::{be16, be32, be64, load, Error, Result, Source};
use crate::xml::{self, Element};
use alloc::{boxed::Box, format, string::String, vec, vec::Vec};
use libtls::crypto::{sha256::Sha256, sha512::Sha512};

const BAD: Error = Error::Damaged("package");
const TABLE: u64 = 64 << 20;

pub struct Entry {
    /// Folders separated by slashes.
    pub path: String,
    at: u64,
    /// Bytes in the archive and unpacked.
    len: u64,
    size: u64,
    encoding: String,
    /// Name of the method and expected value over the bytes in the archive.
    checksum: Option<(String, Vec<u8>)>,
}

pub struct Archive {
    source: Box<dyn Source>,
    heap: u64,
    pub entries: Vec<Entry>,
    /// The packed table of contents. It names the checksum of every entry.
    pub table: Vec<u8>,
    /// Method over the table, signature, and the certificates with the signer first.
    pub signature: Option<(String, Vec<u8>, Vec<Vec<u8>>)>,
}

/// SHA-1 in pieces, as older packages still use it for large files.
pub(crate) struct Sha1 {
    state: [u32; 5],
    block: [u8; 64],
    len: u64,
}
impl Sha1 {
    pub fn new() -> Self {
        Sha1 { state: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0], block: [0; 64], len: 0 }
    }
    fn turn(&mut self) {
        let mut w = [0u32; 80];
        for (w, b) in w.iter_mut().zip(self.block.chunks_exact(4)) {
            *w = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = self.state;
        for (i, w) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => (b & c | !b & d, 0x5a82_7999),
                1 => (b ^ c ^ d, 0x6ed9_eba1),
                2 => (b & c | b & d | c & d, 0x8f1b_bcdcu32),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*w);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, next);
        }
        for (s, v) in self.state.iter_mut().zip([a, b, c, d, e]) {
            *s = s.wrapping_add(v);
        }
    }
    pub fn update(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            let at = (self.len % 64) as usize;
            let n = data.len().min(64 - at);
            self.block[at..at + n].copy_from_slice(&data[..n]);
            self.len += n as u64;
            data = &data[n..];
            if at + n == 64 {
                self.turn();
            }
        }
    }
    pub fn finalize(mut self) -> Vec<u8> {
        let bits = self.len * 8;
        self.update(&[0x80]);
        while self.len % 64 != 56 {
            self.update(&[0]);
        }
        self.update(&bits.to_be_bytes());
        self.state.iter().flat_map(|s| s.to_be_bytes()).collect()
    }
}

enum Hash {
    Sha1(Sha1),
    Sha256(Sha256),
    Sha512(Sha512),
}
impl Hash {
    fn new(name: &str) -> Result<Hash> {
        Ok(match name.to_ascii_lowercase().as_str() {
            "sha1" => Hash::Sha1(Sha1::new()),
            "sha256" => Hash::Sha256(Sha256::new()),
            "sha512" => Hash::Sha512(Sha512::new()),
            _ => return Err(Error::Unsupported("the checksums of this package")),
        })
    }
    fn update(&mut self, data: &[u8]) {
        match self {
            Hash::Sha1(h) => h.update(data),
            Hash::Sha256(h) => h.update(data),
            Hash::Sha512(h) => h.update(data),
        }
    }
    fn finalize(self) -> Vec<u8> {
        match self {
            Hash::Sha1(h) => h.finalize(),
            Hash::Sha256(h) => h.finalize().to_vec(),
            Hash::Sha512(h) => h.finalize().to_vec(),
        }
    }
}

fn hex(text: &str) -> Result<Vec<u8>> {
    let digit = |b: u8| (b as char).to_digit(16).ok_or(BAD);
    let text = text.trim().as_bytes();
    if text.len() % 2 != 0 {
        return Err(BAD);
    }
    text.chunks_exact(2).map(|p| Ok((digit(p[0])? << 4 | digit(p[1])?) as u8)).collect()
}

/// The nesting is bounded by the XML reader.
fn collect(folder: &Element, prefix: &str, out: &mut Vec<Entry>) -> Result<()> {
    for file in folder.all("file") {
        let name = file.value("name").filter(|n| !n.is_empty() && !n.contains('/')).ok_or(BAD)?;
        let path = if prefix.is_empty() { String::from(name) } else { format!("{prefix}/{name}") };
        if let Some(data) = file.child("data") {
            let number = |name| data.number(name).ok_or(BAD);
            let checksum = match data.child("archived-checksum") {
                Some(c) => Some((c.attribute("style").ok_or(BAD)?.into(), hex(&c.text)?)),
                None => None,
            };
            out.push(Entry {
                at: number("offset")?,
                len: number("length")?,
                size: number("size")?,
                encoding: data.child("encoding").and_then(|e| e.attribute("style")).unwrap_or("").into(),
                checksum,
                path: path.clone(),
            });
        }
        collect(file, &path, out)?;
    }
    Ok(())
}

impl Archive {
    pub fn is(source: &dyn Source) -> bool {
        let mut magic = [0; 4];
        source.read_at(0, &mut magic).is_ok() && &magic == b"xar!"
    }

    pub fn open(source: Box<dyn Source>) -> Result<Archive> {
        if !Self::is(&*source) {
            return Err(BAD);
        }
        let head = load(&*source, 0, 28, 28)?;
        let start = be16(&head, 4)? as u64;
        let (packed, size) = (be64(&head, 8)?, be64(&head, 16)?);
        if start < 28 || size > TABLE {
            return Err(BAD);
        }
        let table = load(&*source, start, packed, TABLE)?;
        let heap = start + packed;
        let document = xml::parse(&zlib(&table, size as usize)?)?;
        let toc = document.child("toc").ok_or(BAD)?;
        let mut style = match be32(&head, 24)? {
            1 => String::from("sha1"),
            3 => String::from("sha256"),
            4 => String::from("sha512"),
            _ => String::new(),
        };
        let mut signature = None;
        if let Some(sum) = toc.child("checksum") {
            style = sum.attribute("style").ok_or(BAD)?.to_ascii_lowercase();
            let mut hash = Hash::new(&style)?;
            hash.update(&table);
            let at = heap.checked_add(sum.number("offset").ok_or(BAD)?).ok_or(BAD)?;
            if load(&*source, at, sum.number("size").ok_or(BAD)?, 64)? != hash.finalize() {
                return Err(Error::Damaged("checksum of the package"));
            }
        }
        if let Some(entry) = toc.all("signature").find(|s| s.attribute("style") == Some("RSA")) {
            let at = heap.checked_add(entry.number("offset").ok_or(BAD)?).ok_or(BAD)?;
            let value = load(&*source, at, entry.number("size").ok_or(BAD)?, 1024)?;
            let certificates = entry.child("KeyInfo").and_then(|k| k.child("X509Data")).ok_or(BAD)?
                .all("X509Certificate").take(8).map(|c| crate::plist::base64(&c.text)).collect::<Result<_>>()?;
            signature = Some((style, value, certificates));
        }
        let mut entries = Vec::new();
        collect(toc, "", &mut entries)?;
        Ok(Archive { source, heap, entries, table, signature })
    }

    pub fn find(&self, path: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.path == path)
    }

    fn start(&self, entry: &Entry) -> Result<u64> {
        let at = self.heap.checked_add(entry.at).ok_or(BAD)?;
        at.checked_add(entry.len).filter(|&end| end <= self.source.len()).map(|_| at).ok_or(Error::Truncated)
    }

    /// Compares the checksum. `step` hears of every piece and may end it.
    pub fn verify(&self, entry: &Entry, step: &mut dyn FnMut(u64) -> Result<()>) -> Result<()> {
        let start = self.start(entry)?;
        let (style, wanted) = entry.checksum.as_ref().ok_or(Error::Unsupported("a package without checksums"))?;
        let mut hash = Hash::new(style)?;
        let mut buf = vec![0; entry.len.min(1 << 20) as usize];
        let mut at = 0;
        while at < entry.len {
            let n = (entry.len - at).min(1 << 20) as usize;
            self.source.read_at(start + at, &mut buf[..n])?;
            hash.update(&buf[..n]);
            at += n as u64;
            step(n as u64)?;
        }
        if hash.finalize() == *wanted { Ok(()) } else { Err(Error::Damaged("checksum of the package")) }
    }

    /// A small file, unpacked.
    pub fn content(&self, entry: &Entry, limit: u64) -> Result<Vec<u8>> {
        self.verify(entry, &mut |_| Ok(()))?;
        if entry.size > limit {
            return Err(BAD);
        }
        let data = load(&*self.source, self.start(entry)?, entry.len, limit)?;
        match entry.encoding.as_str() {
            "" | "application/octet-stream" => Ok(data),
            "application/x-gzip" => zlib(&data, entry.size as usize),
            "application/x-bzip2" => bzip2::decode(&data, entry.size as usize),
            _ => Err(Error::Unsupported("the compression of this package")),
        }
    }

    /// Bytes of an entry that the archive itself does not compress.
    pub fn plain<'a>(&'a self, entry: &Entry) -> Result<Plain<'a>> {
        if !matches!(entry.encoding.as_str(), "" | "application/octet-stream") {
            return Err(Error::Unsupported("the compression of this package"));
        }
        Ok(Plain { source: &*self.source, start: self.start(entry)?, len: entry.len })
    }
}

pub struct Plain<'a> {
    source: &'a dyn Source,
    start: u64,
    len: u64,
}
impl Source for Plain<'_> {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, at: u64, buf: &mut [u8]) -> Result<()> {
        if at.checked_add(buf.len() as u64).is_none_or(|end| end > self.len) {
            return Err(Error::Truncated);
        }
        self.source.read_at(self.start + at, buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sha1_in_pieces() {
        let data: Vec<u8> = (0..1000u32).map(|n| (n * 7) as u8).collect();
        for cut in [0, 1, 55, 56, 63, 64, 65, 999] {
            let mut h = Sha1::new();
            h.update(&data[..cut]);
            h.update(&data[cut..]);
            assert_eq!(h.finalize(), libtls::crypto::sha1::sha1(&data));
        }
        assert_eq!(Sha1::new().finalize(), libtls::crypto::sha1::sha1(b""));
    }
}
