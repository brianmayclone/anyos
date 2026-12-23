//! APFS, after Apple's "Apple File System Reference".
use crate::decmpfs;
use crate::read::{bytes, le16, le32, le64, load, Error, Result, Source};
use crate::volume::{extents, node, read_extents, Data, Extent, Kind, Record, Volume, MAX_RECORDS, SIGNATURE, SIGNATURE_PARTS, SIGNATURE_SIZE};
use alloc::{boxed::Box, collections::BTreeMap, string::String, vec, vec::Vec};

const BAD: Error = Error::Damaged("APFS structure");
/// Bounds the size of a tree and thereby loops in it.
const MAX_NODES: u32 = 1 << 20;
const DEPTH: u32 = 16;

struct Disk {
    source: Box<dyn Source>,
    block: u64,
}

impl Disk {
    /// Reads an object and checks its Fletcher-64 checksum.
    fn object(&self, at: u64) -> Result<Vec<u8>> {
        let b = load(&*self.source, at.checked_mul(self.block).ok_or(BAD)?, self.block, self.block)?;
        let (mut low, mut high) = (0u64, 0u64);
        for part in b[8..].chunks(4096) {
            for w in part.chunks_exact(4) {
                low += u32::from_le_bytes([w[0], w[1], w[2], w[3]]) as u64;
                high += low;
            }
            low %= 0xffff_ffff;
            high %= 0xffff_ffff;
        }
        let first = 0xffff_ffff - (low + high) % 0xffff_ffff;
        let second = 0xffff_ffff - (low + first) % 0xffff_ffff;
        if le64(&b, 0)? != second << 32 | first {
            return Err(Error::Damaged("APFS checksum"));
        }
        Ok(b)
    }

    /// Visits all leaf records. `resolve` maps a child to its block.
    fn walk(
        &self,
        at: u64,
        resolve: &dyn Fn(u64) -> Result<u64>,
        f: &mut dyn FnMut(&[u8], &[u8]) -> Result<()>,
    ) -> Result<()> {
        let mut open = Vec::from([(at, 0)]);
        let mut left = MAX_NODES;
        while let Some((at, depth)) = open.pop() {
            left = left.checked_sub(1).ok_or(BAD)?;
            if depth > DEPTH {
                return Err(BAD);
            }
            let b = self.object(at)?;
            let flags = le16(&b, 32)?;
            let count = le32(&b, 36)? as usize;
            let toc = 56 + le16(&b, 40)? as usize;
            let keys = toc + le16(&b, 42)? as usize;
            // The root node ends with a description of the tree.
            let end = b.len() - if flags & 1 != 0 { 40 } else { 0 };
            let (leaf, fixed) = (flags & 2 != 0, flags & 4 != 0);
            if flags & 8 != 0 {
                return Err(Error::Unsupported("sealed APFS volume"));
            }
            for i in 0..count {
                let e = toc + i * if fixed { 4 } else { 8 };
                if e >= keys {
                    return Err(BAD);
                }
                let (k, klen, v, vlen) = if fixed {
                    // Object maps are the only trees with fixed sizes here.
                    (le16(&b, e)?, 16, le16(&b, e + 2)?, if leaf { 16 } else { 8 })
                } else {
                    (le16(&b, e)?, le16(&b, e + 2)?, le16(&b, e + 4)?, le16(&b, e + 6)?)
                };
                let key = bytes(&b, keys + k as usize, klen as usize)?;
                let from = end.checked_sub(v as usize).ok_or(BAD)?;
                let value = b[..end].get(from..from + vlen as usize).ok_or(BAD)?;
                if leaf {
                    f(key, value)?;
                } else {
                    open.push((resolve(le64(value, 0)?)?, depth + 1));
                }
            }
        }
        Ok(())
    }

    /// Current block of every object in an object map.
    fn map(&self, at: u64) -> Result<BTreeMap<u64, u64>> {
        let tree = le64(&self.object(at)?, 48)?;
        let mut newest: BTreeMap<u64, (u64, u64)> = BTreeMap::new();
        self.walk(tree, &Ok, &mut |key, value| {
            let (id, version) = (le64(key, 0)?, le64(key, 8)?);
            let deleted = le32(value, 0)? & 1 != 0;
            let block = if deleted { 0 } else { le64(value, 8)? };
            let slot = newest.entry(id).or_default();
            if version >= slot.0 {
                *slot = (version, block);
            }
            Ok(())
        })?;
        Ok(newest.into_iter().filter(|(_, v)| v.1 != 0).map(|(id, v)| (id, v.1)).collect())
    }
}

#[derive(Default)]
struct Inode {
    stream: u64,
    size: u64,
    mode: u16,
    flags: u32,
    modified: i64,
}

fn inode(v: &[u8]) -> Result<Inode> {
    let mut n = Inode {
        stream: le64(v, 8)?,
        size: 0,
        mode: le16(v, 80)?,
        flags: le32(v, 68)?,
        modified: le64(v, 24)? as i64 / 1_000_000_000,
    };
    if v.len() > 96 {
        let count = le16(v, 92)? as usize;
        let mut data = 96 + count * 4;
        for i in 0..count {
            let field = bytes(v, 96 + i * 4, 4)?;
            // The data stream holds the size of the file.
            if field[0] == 8 {
                n.size = le64(v, data)?;
            }
            data += (le16(field, 2)? as usize + 7) & !7;
        }
    }
    Ok(n)
}

fn text(data: &[u8]) -> Result<String> {
    let data = data.strip_suffix(&[0]).unwrap_or(data);
    core::str::from_utf8(data).map(String::from).map_err(|_| Error::Damaged("file name"))
}

enum Attribute {
    Inline(Vec<u8>),
    Stream(u64, u64),
}

pub fn open(source: Box<dyn Source>) -> Result<Volume> {
    let head = load(&*source, 0, 4096, 4096)?;
    let block = le32(&head, 36)? as u64;
    if !block.is_power_of_two() || !(4096..=65536).contains(&block) {
        return Err(BAD);
    }
    let disk = Disk { source, block };

    // The newest complete superblock is in the checkpoint area.
    let (count, base) = (le32(&head, 104)?, le64(&head, 112)?);
    if count > 1 << 16 {
        return Err(Error::Unsupported("APFS checkpoint layout"));
    }
    let mut best: Option<Vec<u8>> = None;
    for at in core::iter::once(0).chain((0..count as u64).map(|i| base.saturating_add(i))) {
        let Ok(b) = disk.object(at) else { continue };
        if &b[32..36] == b"NXSB" && best.as_ref().is_none_or(|o| le64(o, 16).ok() < le64(&b, 16).ok()) {
            best = Some(b);
        }
    }
    let container = best.ok_or(BAD)?;
    let objects = disk.map(le64(&container, 160)?)?;
    let id = (0..100).map(|i| le64(&container, 184 + i * 8)).find(|id| *id != Ok(0)).ok_or(BAD)??;
    let v = disk.object(*objects.get(&id).ok_or(BAD)?)?;
    if &v[32..36] != b"APSB" {
        return Err(BAD);
    }
    if le64(&v, 264)? & 1 == 0 {
        return Err(Error::Unsupported("encrypted APFS volume"));
    }
    let hashed = le64(&v, 56)? & 9 != 0;
    let title = &v[704..960];
    let name = text(&title[..title.iter().position(|&b| b == 0).unwrap_or(256)])?;
    let objects = disk.map(le64(&v, 128)?)?;
    let resolve = |id: u64| objects.get(&id).copied().ok_or(BAD);

    let mut inodes: BTreeMap<u64, Inode> = BTreeMap::new();
    let mut names: Vec<(u64, u64, String)> = Vec::new();
    let mut pieces: BTreeMap<u64, Vec<(u64, u64, u64)>> = BTreeMap::new();
    let mut attributes: BTreeMap<(u64, u8), Attribute> = BTreeMap::new();
    let mut signed: BTreeMap<u64, Vec<String>> = BTreeMap::new();
    let mut total = 0;
    disk.walk(resolve(le64(&v, 136)?)?, &resolve, &mut |key, value| {
        total += 1;
        if total > MAX_RECORDS {
            return Err(BAD);
        }
        let head = le64(key, 0)?;
        let id = head & ((1 << 60) - 1);
        match head >> 60 {
            3 => {
                inodes.insert(id, inode(value)?);
            }
            4 => {
                let kind = match text(bytes(key, 10, le16(key, 8)? as usize)?)?.as_str() {
                    "com.apple.fs.symlink" => 0,
                    "com.apple.decmpfs" => 1,
                    "com.apple.ResourceFork" => 2,
                    // The parts of a signature, in the order of their names.
                    name if name.starts_with(SIGNATURE) => {
                        let list = signed.entry(id).or_default();
                        if list.len() == SIGNATURE_PARTS {
                            return Err(BAD);
                        }
                        list.push(String::from(name));
                        2 + list.len() as u8
                    }
                    _ => return Ok(()),
                };
                let data = bytes(value, 4, le16(value, 2)? as usize)?;
                let a = if le16(value, 0)? & 1 != 0 {
                    Attribute::Stream(le64(data, 0)?, le64(data, 8)?)
                } else {
                    Attribute::Inline(data.to_vec())
                };
                attributes.insert((id, kind), a);
            }
            8 => {
                let len = le64(value, 0)? & ((1 << 56) - 1);
                pieces.entry(id).or_default().push((le64(key, 8)?, le64(value, 8)?, len.div_ceil(block)));
            }
            9 => {
                let (at, len) =
                    if hashed { (12, le32(key, 8)? as usize & 1023) } else { (10, le16(key, 8)? as usize) };
                names.push((id, le64(value, 0)?, text(bytes(key, at, len)?)?));
            }
            _ => {}
        }
        Ok(())
    })?;
    for list in pieces.values_mut() {
        list.sort_unstable();
    }

    let stream = |id: u64, size: u64| -> Result<Vec<Extent>> {
        let list = pieces.get(&id).map_or(&[][..], |l| l);
        // Block 0 marks a hole.
        extents(list.iter().copied().filter(|p| p.1 != 0), block, size)
    };
    let mut records = Vec::with_capacity(names.len());
    for (parent, id, name) in names {
        let i = inodes.get(&id).ok_or(BAD)?;
        let kind = match i.mode & 0o170000 {
            0o040000 => Kind::Folder,
            0o120000 => Kind::Link,
            0o100000 => Kind::File,
            _ => continue,
        };
        let mut n = node(name, kind);
        (n.mode, n.modified) = (i.mode & 0o7777, i.modified);
        if kind == Kind::Link {
            let Some(Attribute::Inline(target)) = attributes.get(&(id, 0)) else { return Err(BAD) };
            let target = target.strip_suffix(&[0]).unwrap_or(target).to_vec();
            (n.size, n.data) = (target.len() as u64, Data::Bytes(target));
        } else if kind == Kind::File && i.flags & 0x20 != 0 {
            let fork = match attributes.get(&(id, 2)) {
                Some(Attribute::Stream(s, size)) => Some((stream(*s, *size)?, *size)),
                Some(Attribute::Inline(_)) => return Err(Error::Unsupported("small resource fork")),
                None => None,
            };
            let Some(Attribute::Inline(header)) = attributes.get(&(id, 1)) else { return Err(BAD) };
            (n.data, n.size) = decmpfs::open(header, fork)?;
        } else if kind == Kind::File {
            (n.data, n.size) = (Data::Extents(stream(i.stream, i.size)?), i.size);
        }
        for (part, name) in signed.get(&id).into_iter().flatten().enumerate() {
            let content = match attributes.get(&(id, 3 + part as u8)) {
                Some(Attribute::Inline(data)) => data.clone(),
                Some(Attribute::Stream(s, size)) if *size <= SIGNATURE_SIZE => {
                    let mut data = vec![0; *size as usize];
                    read_extents(&*disk.source, &stream(*s, *size)?, 0, &mut data)?;
                    data
                }
                _ => continue,
            };
            n.signature.push((name.clone(), content));
        }
        records.push(Record { parent, id, node: n });
    }
    Volume::build(name, disk.source, 2, records)
}
