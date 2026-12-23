//! The `.dmg` container and partition tables.
use crate::codec;
use crate::plist;
use crate::read::{be32, be64, le32, le64, load, Error, Result, Source};
use alloc::{boxed::Box, vec, vec::Vec};
use core::cell::RefCell;

/// Small files share runs of up to a few MiB and are not read in their order.
const CACHE: u64 = 64 << 20;
const SECTOR: u64 = 512;
/// Images use chunks of up to one or a few MiB.
const CHUNK: u64 = 64 << 20;
const TABLES: u64 = 64 << 20;

#[derive(Clone, Copy)]
struct Run {
    method: u32,
    start: u64,
    len: u64,
    offset: u64,
    packed: u64,
}

struct Checksum {
    runs: core::ops::Range<usize>,
    crc: u32,
}

pub struct Image {
    file: Box<dyn Source>,
    len: u64,
    /// Sorted by start, without overlap.
    runs: Vec<Run>,
    checksums: Vec<Checksum>,
    /// Unpacked runs, the last used one at the end.
    cache: RefCell<Vec<(usize, Vec<u8>)>>,
}

pub enum Opened {
    Image(Image),
    /// The file is a plain disk without a container.
    Raw(Box<dyn Source>),
}

impl Image {
    pub fn open(file: Box<dyn Source>) -> Result<Opened> {
        let size = file.len();
        let mut start = [0; 8];
        if size < 512 {
            return Err(Error::Truncated);
        }
        file.read_at(0, &mut start)?;
        if &start == b"encrcdsa" {
            return Err(Error::Unsupported("encrypted disk image"));
        }
        let k = load(&*file, size - 512, 512, 512)?;
        if &k[..4] != b"koly" {
            return Ok(Opened::Raw(file));
        }
        if be32(&k, 60)? > 1 {
            return Err(Error::Unsupported("disk image in several files"));
        }
        let base = be64(&k, 24)?;
        if be64(&k, 224)? == 0 {
            return Err(Error::Unsupported("disk image with a resource fork only"));
        }
        let list = plist::parse(&load(&*file, be64(&k, 216)?, be64(&k, 224)?, TABLES)?)?;
        let tables = list.get("resource-fork").and_then(|r| r.get("blkx")).ok_or(Error::Damaged("no block table"))?;
        let (mut runs, mut checksums) = (Vec::new(), Vec::new());
        for table in tables.list() {
            let t = table.get("Data").and_then(|d| d.data()).ok_or(Error::Damaged("block table"))?;
            let first = runs.len();
            add_table(t, base, size, &mut runs)?;
            if be32(t, 64)? == 2 {
                checksums.push(Checksum { runs: first..runs.len(), crc: be32(t, 72)? });
            }
        }
        // Tables come in disk order. The checksums refer to positions in it.
        if runs.windows(2).any(|w| w[0].start + w[0].len > w[1].start) {
            return Err(Error::Damaged("overlapping blocks"));
        }
        let end = runs.last().map_or(0, |r| r.start + r.len);
        let len = be64(&k, 492)?.checked_mul(SECTOR).ok_or(Error::Damaged("image size"))?.max(end);
        Ok(Opened::Image(Image { file, len, runs, checksums, cache: RefCell::new(Vec::new()) }))
    }

    fn unpack(&self, r: &Run) -> Result<Vec<u8>> {
        let packed = load(&*self.file, r.offset, r.packed, CHUNK)?;
        let limit = r.len as usize;
        let data = match r.method {
            0x8000_0004 => codec::adc::decode(&packed, limit),
            0x8000_0005 => codec::zlib(&packed, limit),
            0x8000_0006 => codec::bzip2::decode(&packed, limit),
            0x8000_0007 => codec::lzfse::decode(&packed, limit),
            0x8000_0008 => codec::xz(&packed, limit),
            _ => Err(Error::Unsupported("compression of this disk image")),
        }?;
        if data.len() != limit { Err(Error::Damaged("block size")) } else { Ok(data) }
    }

    /// Compares the stored CRC-32 of every partition. Reads the whole image.
    pub fn verify(&self) -> Result<()> {
        let mut buf = vec![0; 1 << 20];
        for sum in &self.checksums {
            let mut crc = !0u32;
            // Blocks marked as unused do not count.
            for r in self.runs[sum.runs.clone()].iter().filter(|r| r.method != 2) {
                let mut at = 0;
                while at < r.len {
                    let n = (r.len - at).min(buf.len() as u64) as usize;
                    self.read_at(r.start + at, &mut buf[..n])?;
                    crc = buf[..n].iter().fold(crc, |c, &b| c >> 8 ^ CRC[(c as u8 ^ b) as usize]);
                    at += n as u64;
                }
            }
            if !crc != sum.crc {
                return Err(Error::Damaged("checksum"));
            }
        }
        Ok(())
    }
}

const fn crc_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let (mut c, mut k) = (i as u32, 0);
        while k < 8 {
            c = if c & 1 != 0 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}
static CRC: [u32; 256] = crc_table();

fn add_table(t: &[u8], base: u64, size: u64, runs: &mut Vec<Run>) -> Result<()> {
    const BAD: Error = Error::Damaged("block table");
    if be32(t, 0)?.to_be_bytes() != *b"mish" {
        return Err(BAD);
    }
    let (first, data) = (be64(t, 8)?, be64(t, 24)?);
    let count = be32(t, 200)? as usize;
    if count > (t.len() - 204) / 40 {
        return Err(BAD);
    }
    for i in 0..count {
        let at = 204 + i * 40;
        let method = be32(t, at)?;
        // Comments and the end mark hold no data.
        if method == 0x7fff_fffe || method == 0xffff_ffff {
            continue;
        }
        let sectors = |n: u64| n.checked_mul(SECTOR).filter(|&n| n < 1 << 60).ok_or(BAD);
        let run = Run {
            method,
            start: sectors(first.checked_add(be64(t, at + 8)?).ok_or(BAD)?)?,
            len: sectors(be64(t, at + 16)?)?,
            offset: be64(t, at + 24)?.checked_add(base).and_then(|o| o.checked_add(data)).ok_or(BAD)?,
            packed: be64(t, at + 32)?,
        };
        if run.len == 0 {
            continue;
        }
        let empty = method == 0 || method == 2;
        if !empty && run.offset.checked_add(run.packed).is_none_or(|end| end > size) {
            return Err(Error::Truncated);
        }
        if method == 1 && run.packed != run.len || method > 2 && run.len > CHUNK {
            return Err(BAD);
        }
        runs.push(run);
    }
    Ok(())
}

impl Source for Image {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, mut at: u64, mut buf: &mut [u8]) -> Result<()> {
        if at.checked_add(buf.len() as u64).is_none_or(|end| end > self.len) {
            return Err(Error::Truncated);
        }
        let mut i = self.runs.partition_point(|r| r.start + r.len <= at);
        while !buf.is_empty() {
            let run = self.runs.get(i);
            // Gaps between the runs read as zeros.
            let (inside, end) = match run {
                Some(r) if r.start <= at => (true, r.start + r.len),
                Some(r) => (false, r.start),
                None => (false, self.len),
            };
            let n = (end - at).min(buf.len() as u64) as usize;
            let (part, rest) = buf.split_at_mut(n);
            match run {
                Some(r) if inside && r.method == 1 => self.file.read_at(r.offset + (at - r.start), part)?,
                Some(r) if inside && r.method > 2 => {
                    let mut cache = self.cache.borrow_mut();
                    let entry = match cache.iter().position(|(n, _)| *n == i) {
                        Some(at) => cache.remove(at),
                        None => {
                            // Room first, so the limit also holds while unpacking.
                            let mut used = r.len + cache.iter().map(|(_, d)| d.len() as u64).sum::<u64>();
                            while used > CACHE && !cache.is_empty() {
                                used -= cache.remove(0).1.len() as u64;
                            }
                            (i, self.unpack(r)?)
                        }
                    };
                    cache.push(entry);
                    let from = (at - r.start) as usize;
                    if let Some((_, data)) = cache.last() {
                        part.copy_from_slice(&data[from..from + n]);
                    }
                }
                _ => part.fill(0),
            }
            i += inside as usize;
            at += n as u64;
            buf = rest;
        }
        Ok(())
    }
}

fn is_volume(disk: &dyn Source, start: u64) -> bool {
    let mut b = [0; 36];
    let mut h = [0; 2];
    disk.read_at(start, &mut b).is_ok() && &b[32..] == b"NXSB"
        || start.checked_add(1024).is_some_and(|at| disk.read_at(at, &mut h).is_ok()) && (&h == b"H+" || &h == b"HX")
}

/// Start and length of the first supported file system.
pub fn find_volume(disk: &dyn Source) -> Result<(u64, u64)> {
    let size = disk.len();
    if is_volume(disk, 0) {
        return Ok((0, size));
    }
    let mut found = Vec::new();
    for block in [512u64, 2048, 4096] {
        let Ok(head) = load(disk, block, 512, 512) else { continue };
        if head.starts_with(b"EFI PART") {
            let (table, count, entry) = (le64(&head, 72)?, le32(&head, 80)? as u64, le32(&head, 84)? as u64);
            if !(128..=4096).contains(&entry) || count > 1024 {
                return Err(Error::Damaged("partition table"));
            }
            let at = table.checked_mul(block).ok_or(Error::Damaged("partition table"))?;
            let t = load(disk, at, count * entry, 4 << 20)?;
            for e in t.chunks_exact(entry as usize) {
                found.push((le64(e, 32)?, le64(e, 40)?.saturating_add(1).saturating_sub(le64(e, 32)?), block));
            }
        } else if head.starts_with(b"PM") {
            for i in 0..(be32(&head, 4)? as u64).min(256) {
                let e = load(disk, block * (i + 1), 512, 512)?;
                found.push((be32(&e, 8)? as u64, be32(&e, 12)? as u64, block));
            }
        }
    }
    if let Ok(mbr) = load(disk, 0, 512, 512) {
        if mbr[510..] == [0x55, 0xaa] {
            for e in mbr[446..510].chunks_exact(16) {
                found.push((le32(e, 8)? as u64, le32(e, 12)? as u64, 512));
            }
        }
    }
    for (start, len, block) in found {
        let (Some(start), Some(len)) = (start.checked_mul(block), len.checked_mul(block)) else { continue };
        if start < size && len != 0 && is_volume(disk, start) {
            return Ok((start, len.min(size - start)));
        }
    }
    Err(Error::Unsupported("no HFS+ or APFS file system in this image"))
}
