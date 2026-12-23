//! HFS+, after Apple Technical Note TN1150.
use crate::decmpfs;
use crate::read::{be16, be32, be64, bytes, load, Error, Result, Source};
use crate::volume::{extents, node, read_extents, Data, Extent, Kind, Record, Volume, MAX_RECORDS, SIGNATURE, SIGNATURE_PARTS, SIGNATURE_SIZE};
use alloc::{boxed::Box, collections::BTreeMap, string::String, vec, vec::Vec};

const BAD: Error = Error::Damaged("HFS+ structure");
/// Seconds from 1904 to 1970.
const EPOCH: i64 = 2_082_844_800;
/// Catalogs of real images stay far below.
const MAX_TREE: u64 = 1 << 30;

type Runs = Vec<(u32, u32)>;

struct Disk {
    source: Box<dyn Source>,
    block: u64,
    /// Runs beyond the first eight, by fork type, file and start block.
    overflow: BTreeMap<(u8, u32, u32), Runs>,
}

fn runs(data: &[u8], at: usize) -> Result<Runs> {
    let mut list = Vec::new();
    for i in 0..8 {
        let (start, count) = (be32(data, at + i * 8)?, be32(data, at + i * 8 + 4)?);
        if count == 0 {
            break;
        }
        list.push((start, count));
    }
    Ok(list)
}

impl Disk {
    /// Reads the 80-byte description of a fork.
    fn fork(&self, data: &[u8], at: usize, file: u32, kind: u8) -> Result<(Vec<Extent>, u64)> {
        let (size, blocks) = (be64(data, at)?, be32(data, at + 12)?);
        if size > blocks as u64 * self.block {
            return Err(BAD);
        }
        let mut list = runs(data, at + 16)?;
        let mut have = list.iter().try_fold(0u32, |n, r| n.checked_add(r.1)).ok_or(BAD)?;
        while have < blocks {
            let more = self.overflow.get(&(kind, file, have)).ok_or(BAD)?;
            for r in more {
                have = have.checked_add(r.1).ok_or(BAD)?;
                list.push(*r);
            }
        }
        let mut at = 0;
        let placed = list.into_iter().map(|(start, count)| {
            let from = at;
            at += count as u64 * self.block;
            (from, start as u64, count as u64)
        });
        Ok((extents(placed, self.block, size)?, size))
    }

    /// Calls `f` with key and data of every leaf record.
    fn leaves(&self, fork: &(Vec<Extent>, u64), mut f: impl FnMut(&[u8], &[u8]) -> Result<()>) -> Result<()> {
        let size = fork.1;
        if size == 0 {
            return Ok(());
        }
        if size > MAX_TREE {
            return Err(BAD);
        }
        let mut head = [0; 40];
        if size < 512 {
            return Err(BAD);
        }
        read_extents(&*self.source, &fork.0, 0, &mut head)?;
        let node_size = be16(&head, 32)? as usize;
        if !node_size.is_power_of_two() || node_size < 512 {
            return Err(BAD);
        }
        let mut next = be32(&head, 24)?;
        let mut left = size / node_size as u64;
        let mut n = vec![0; node_size];
        while next != 0 {
            left = left.checked_sub(1).ok_or(BAD)?;
            let at = next as u64 * node_size as u64;
            if at + node_size as u64 > size {
                return Err(BAD);
            }
            read_extents(&*self.source, &fork.0, at, &mut n)?;
            next = be32(&n, 0)?;
            if n[8] != 0xff {
                return Err(BAD);
            }
            let count = be16(&n, 10)? as usize;
            if (count + 1) * 2 > node_size - 14 {
                return Err(BAD);
            }
            let offset = |i: usize| be16(&n, node_size - 2 * (i + 1)).map(|o| o as usize);
            for i in 0..count {
                let (from, to) = (offset(i)?, offset(i + 1)?);
                let record = n.get(from..to).ok_or(BAD)?;
                let key = be16(record, 0)? as usize;
                // Data starts at an even position behind the key.
                let data = record.get((2 + key + 1) & !1..).ok_or(BAD)?;
                f(bytes(record, 2, key)?, data)?;
            }
        }
        Ok(())
    }
}

fn utf16(data: &[u8], at: usize, len: usize) -> Result<String> {
    let units = bytes(data, at, len * 2)?.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]));
    Ok(char::decode_utf16(units).map(|c| c.unwrap_or('\u{fffd}')).collect())
}

pub fn open(source: Box<dyn Source>) -> Result<Volume> {
    let h = load(&*source, 1024, 512, 512)?;
    if &h[..2] != b"H+" && &h[..2] != b"HX" {
        return Err(Error::Unsupported("file system of this image"));
    }
    let block = be32(&h, 40)? as u64;
    if !block.is_power_of_two() || !(512..=1 << 20).contains(&block) {
        return Err(BAD);
    }
    let mut disk = Disk { source, block, overflow: BTreeMap::new() };

    let mut overflow = BTreeMap::new();
    let file = disk.fork(&h, 192, 3, 0)?;
    disk.leaves(&file, |key, data| {
        overflow.insert((bytes(key, 0, 1)?[0], be32(key, 2)?, be32(key, 6)?), runs(data, 0)?);
        Ok(())
    })?;
    disk.overflow = overflow;
    // An empty list would never advance.
    disk.overflow.retain(|_, r| !r.is_empty());

    // Compression headers and signatures from the attribute file.
    let mut packed: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    let mut signed: BTreeMap<u32, Vec<(String, Vec<u8>)>> = BTreeMap::new();
    let file = disk.fork(&h, 352, 8, 0)?;
    disk.leaves(&file, |key, data| {
        let len = be16(key, 10)? as usize;
        let (kind, title, id) = (be32(data, 0)?, utf16(key, 12, len)?, be32(key, 2)?);
        let inline = || bytes(data, 16, be32(data, 12)? as usize).map(<[u8]>::to_vec);
        if kind == 0x10 && title == "com.apple.decmpfs" {
            packed.insert(id, inline()?);
        } else if title.starts_with(SIGNATURE) && matches!(kind, 0x10 | 0x20) {
            let list = signed.entry(id).or_default();
            if list.len() == SIGNATURE_PARTS {
                return Err(BAD);
            }
            let content = if kind == 0x10 {
                inline()?
            } else {
                // Large ones have extents of their own. More than eight are left out.
                let size = be64(data, 8)?;
                let blocks = runs(data, 24)?.iter().map(|r| r.1 as u64).sum::<u64>();
                if size > SIGNATURE_SIZE || blocks < be32(data, 20)? as u64 {
                    return Ok(());
                }
                let (place, size) = disk.fork(data, 8, id, 0)?;
                let mut content = vec![0; size as usize];
                read_extents(&*disk.source, &place, 0, &mut content)?;
                content
            };
            list.push((title, content));
        }
        Ok(())
    })?;

    struct File {
        record: Vec<u8>,
        link: Option<u32>,
    }
    let mut records = Vec::new();
    let mut files: Vec<(usize, File)> = Vec::new();
    // Contents of hard links, by number.
    let mut shared: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    let (mut name, mut private) = (String::new(), None);
    let file = disk.fork(&h, 272, 4, 0)?;
    disk.leaves(&file, |key, data| {
        let parent = be32(key, 0)?;
        let title = utf16(key, 6, be16(key, 4)? as usize)?;
        let kind = be16(data, 0)?;
        if kind != 1 && kind != 2 {
            return Ok(());
        }
        if records.len() >= MAX_RECORDS {
            return Err(BAD);
        }
        let id = be32(data, 8)?;
        if parent == 1 {
            name = title;
            return Ok(());
        }
        if parent == 2 && title.trim_start_matches('\0') == "HFS+ Private Data" {
            private = Some(id);
            return Ok(());
        }
        if parent == 2 && title.starts_with(".HFS+ Private Directory Data") {
            return Ok(());
        }
        let mode = be16(data, 42)?;
        let mut n = node(title, if kind == 1 { Kind::Folder } else { Kind::File });
        n.modified = be32(data, 16)? as i64 - EPOCH;
        if mode & 0o7777 != 0 {
            n.mode = mode & 0o7777;
        } else if kind == 2 {
            n.mode = 0o644;
        }
        if kind == 2 {
            if mode & 0o170000 == 0o120000 {
                n.kind = Kind::Link;
            }
            let record = bytes(data, 0, 248)?.to_vec();
            let link = (&record[48..56] == b"hlnkhfs+").then_some(be32(data, 44)?);
            files.push((records.len(), File { record, link }));
        }
        records.push(Record { parent: parent as u64, id: id as u64, node: n });
        Ok(())
    })?;

    if let Some(private) = private {
        for (index, f) in &files {
            let r = &records[*index];
            if r.parent == private as u64 {
                if let Some(number) = r.node.name.strip_prefix("iNode").and_then(|n| n.parse().ok()) {
                    shared.insert(number, f.record.clone());
                }
            }
        }
    }
    for (index, f) in &files {
        let n = &mut records[*index].node;
        let record = match f.link {
            Some(number) => {
                let r = shared.get(&number).ok_or(Error::Damaged("hard link"))?;
                n.mode = be16(r, 42)? & 0o7777;
                r
            }
            None => &f.record,
        };
        let id = be32(record, 8)?;
        if let Some(list) = signed.get(&id) {
            n.signature = list.clone();
        }
        if record[41] & 0x20 != 0 {
            let header = packed.get(&id).ok_or(BAD)?;
            (n.data, n.size) = decmpfs::open(header, Some(disk.fork(record, 168, id, 0xff)?))?;
        } else {
            let (list, size) = disk.fork(record, 88, id, 0)?;
            (n.data, n.size) = (Data::Extents(list), size);
        }
    }
    Volume::build(name, disk.source, 2, records)
}
