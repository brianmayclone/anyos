//! UDF (ECMA-167 and the OSTA specifications up to 2.60), as on DVDs, Blu-ray
//! discs and the installation media of Windows. Rewritable media with a table
//! of moved or replaced blocks are not supported.
use crate::{half, names, word, Error, Item, Kind, Part, Reader, Result, HOLE};
use crate::{FIRST_DESCRIPTOR, MOST_DESCRIPTORS, MOST_FOLDER_BYTES, MOST_PARTS, MOST_TEXT, PIECE, SECTOR};
use alloc::{collections::BTreeSet, string::String, vec, vec::Vec};

/// Descriptors of the volume, together with those they refer to.
const MOST_VOLUME_SECTORS: usize = 256;
const MOST_PARTITIONS: usize = 16;
/// Pieces of all files together, and sectors that list them.
const MOST_PIECES: usize = 1 << 20;
const MOST_LINK_BYTES: u64 = 4096;
/// A folder entry without its name.
const ENTRY: usize = 38;

const FOLDER: u8 = 4;
const LINK: u8 = 12;

enum Partition {
    /// Position of its first byte.
    Plain(u64),
    /// Folders and file entries lie in a file of their own.
    Metadata(Vec<Part>),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Address {
    partition: u16,
    block: u64,
}

impl Address {
    /// From a "long" address, behind its length.
    fn long(data: &[u8], at: usize) -> Self {
        Address { block: word(data, at + 4), partition: half(data, at + 8) as u16 }
    }
}

struct Node {
    kind: u8,
    parts: Vec<Part>,
    modified: u32,
}

pub(super) struct Disc {
    pub label: String,
    partitions: Vec<Partition>,
    root: Address,
    /// What is left of `MOST_PIECES`.
    left: usize,
}

/// The kind of a descriptor whose checksums are right.
fn tag(data: &[u8]) -> Option<u64> {
    let head = data.get(..16)?;
    let sum = head.iter().enumerate().filter(|(at, _)| *at != 4).fold(0u8, |sum, (_, b)| sum.wrapping_add(*b));
    if sum != head[4] {
        return None;
    }
    // A longer one cannot be checked here.
    let fits = data.get(16..16 + half(head, 10) as usize).is_none_or(|body| crc(body) == half(head, 8) as u16);
    fits.then(|| half(head, 0))
}

fn crc(data: &[u8]) -> u16 {
    data.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ (*byte as u16) << 8, |crc, _| if crc & 0x8000 != 0 { crc << 1 ^ 0x1021 } else { crc << 1 })
    })
}

/// Text with one or two bytes for each character.
fn text(raw: &[u8]) -> String {
    match raw {
        [8 | 254, rest @ ..] => rest.iter().map(|b| *b as char).collect(),
        [16 | 255, rest @ ..] => names::wide(rest),
        _ => String::new(),
    }
}

fn seconds(date: &[u8]) -> u32 {
    let zone = half(date, 0) as u16;
    // Minutes in 12 bits with a sign.
    let minutes = ((zone << 4) as i16) >> 4;
    let quarters = if zone >> 12 == 1 && (-1440..=1440).contains(&minutes) { minutes / 15 } else { 0 };
    match (u8::try_from(half(date, 2).wrapping_sub(1900)), date.get(4..9)) {
        (Ok(year), Some(rest)) => names::seconds(&[year, rest[0], rest[1], rest[2], rest[3], rest[4], quarters as i8 as u8]),
        _ => 0,
    }
}

/// The target of a link, from its pieces.
fn target(mut data: &[u8]) -> String {
    let mut out = String::new();
    while let [kind, len, _, _, rest @ ..] = data {
        let Some((name, rest)) = rest.split_at_checked(*len as usize) else { break };
        data = rest;
        if matches!(kind, 1 | 2) {
            out = String::from("/");
            continue;
        }
        if !out.is_empty() && !out.ends_with('/') {
            out.push('/');
        }
        match kind {
            3 => out.push_str(".."),
            4 => out.push('.'),
            _ => out.push_str(&text(name)),
        }
    }
    out
}

impl Disc {
    fn add(&mut self, parts: &mut Vec<Part>, part: Part) -> Result<()> {
        if let Some(last) = parts.last_mut() {
            let follows = if last.start == HOLE { part.start == HOLE } else { last.start + last.len == part.start };
            if follows {
                last.len += part.len;
                return Ok(());
            }
        }
        self.spend()?;
        parts.push(part);
        Ok(())
    }

    fn spend(&mut self) -> Result<()> {
        self.left = self.left.checked_sub(1).ok_or(Error::TooLarge)?;
        Ok(())
    }

    /// Where consecutive blocks of a partition lie in the image.
    fn locate(&mut self, from: Address, mut len: u64, parts: &mut Vec<Part>) -> Result<()> {
        let mut offset = from.block * SECTOR as u64;
        let mut at = 0;
        while len > 0 {
            let part = match self.partitions.get(from.partition as usize).ok_or(Error::Damaged)? {
                Partition::Plain(start) => Part { start: start + offset, len },
                Partition::Metadata(file) => {
                    let piece = *file.get(at).ok_or(Error::Damaged)?;
                    at += 1;
                    if offset >= piece.len {
                        offset -= piece.len;
                        continue;
                    }
                    let start = if piece.start == HOLE { HOLE } else { piece.start + offset };
                    Part { start, len: len.min(piece.len - offset) }
                }
            };
            offset = 0;
            len -= part.len;
            self.add(parts, part)?;
        }
        Ok(())
    }

    /// Read one block with a descriptor. Returns its position and kind.
    fn block<F: FnMut(u64, &mut [u8]) -> bool>(
        &mut self, reader: &mut Reader<F>, from: Address, sector: &mut [u8],
    ) -> Result<(u64, u64)> {
        let mut parts = Vec::new();
        self.locate(from, SECTOR as u64, &mut parts)?;
        // It was only looked up, nothing stays in memory.
        self.left += parts.len();
        let [part] = parts[..] else { return Err(Error::Damaged) };
        reader.fill(part.start, sector)?;
        Ok((part.start, tag(sector).ok_or(Error::Damaged)?))
    }

    /// The entry of a file or folder.
    fn node<F: FnMut(u64, &mut [u8]) -> bool>(&mut self, reader: &mut Reader<F>, from: Address) -> Result<Node> {
        let mut sector = vec![0; SECTOR];
        let (start, kind) = self.block(reader, from, &mut sector)?;
        let (date, body) = match kind {
            261 => (84, 176),
            266 => (92, 216),
            _ => return Err(Error::Damaged),
        };
        let size = word(&sector, 56) | word(&sector, 60) << 32;
        let first = body + word(&sector, body - 8) as usize;
        let count = word(&sector, body - 4) as usize;
        let mut list = sector.get(first..).and_then(|rest| rest.get(..count)).ok_or(Error::Damaged)?.to_vec();
        let mut node = Node { kind: sector[27], parts: Vec::new(), modified: seconds(&sector[date..date + 12]) };
        let long = match half(&sector, 34) & 7 {
            0 => false,
            1 => true,
            3 => {
                let len = size.min(count as u64);
                if len > 0 {
                    self.add(&mut node.parts, Part { start: start + first as u64, len })?;
                }
                return Ok(node);
            }
            _ => return Err(Error::Damaged),
        };
        let mut rest = size;
        let mut at = 0;
        while rest > 0 {
            let Some(piece) = list.get(at..at + if long { 16 } else { 8 }) else { break };
            at += piece.len();
            let len = word(piece, 0) & 0x3FFF_FFFF;
            if len == 0 {
                break;
            }
            let to = if long { Address::long(piece, 0) } else { Address { block: word(piece, 4), ..from } };
            let used = len.min(rest);
            match word(piece, 0) >> 30 {
                0 => self.locate(to, used, &mut node.parts)?,
                // The list continues in another block. This may not go on forever.
                3 => {
                    self.spend()?;
                    if self.block(reader, to, &mut sector)?.1 != 258 {
                        return Err(Error::Damaged);
                    }
                    let count = word(&sector, 20) as usize;
                    list = sector[24..].get(..count).ok_or(Error::Damaged)?.to_vec();
                    at = 0;
                    continue;
                }
                _ => self.add(&mut node.parts, Part { start: HOLE, len: used })?,
            }
            if node.parts.len() > MOST_PARTS {
                return Err(Error::TooLarge);
            }
            rest -= used;
        }
        Ok(node)
    }
}

/// Partitions with their numbers, and the volume that is made of them.
struct Volume {
    partitions: Vec<(u64, u64, u64)>,
    logical: Vec<u8>,
}

impl<F: FnMut(u64, &mut [u8]) -> bool> Reader<F> {
    /// None if the image has no UDF, or one that is not supported.
    pub(super) fn disc(&mut self) -> Result<Option<Disc>> {
        let mut sector = vec![0; SECTOR];
        if !self.announced(&mut sector) {
            return Ok(None);
        }
        let last = self.size / SECTOR as u64;
        let anchor = [256, last.wrapping_sub(1), last.wrapping_sub(257)].into_iter().any(|at| {
            at.checked_mul(SECTOR as u64).is_some_and(|at| self.fill(at, &mut sector).is_ok()) && tag(&sector) == Some(2)
        });
        if !anchor {
            return Ok(None);
        }
        // The second list is a copy of the first.
        let lists = [16, 24].map(|at| (word(&sector, at + 4), word(&sector, at)));
        let volume = lists.into_iter().find_map(|(at, len)| self.volume(at, len)).ok_or(Error::Damaged)?;
        let logical = &volume.logical;
        if word(logical, 212) != SECTOR as u64 {
            return Ok(None);
        }
        let label = &logical[84..212];
        let label = text(label.get(..label[127] as usize).unwrap_or(&[]));
        let mut disc = Disc {
            label: String::from(label.trim_matches(['\0', ' '])),
            partitions: Vec::new(),
            root: Address::long(logical, 248),
            left: MOST_PIECES,
        };
        let mut maps = logical.get(440..).and_then(|maps| maps.get(..word(logical, 264) as usize)).ok_or(Error::Damaged)?;
        for _ in 0..(word(logical, 268) as usize).min(MOST_PARTITIONS) {
            let len = *maps.get(1).ok_or(Error::Damaged)? as usize;
            let (map, rest) = maps.split_at_checked(len).filter(|_| len >= 6).ok_or(Error::Damaged)?;
            maps = rest;
            let metadata = map[0] == 2 && map.get(5..28).is_some_and(|name| name.starts_with(b"*UDF Metadata Partition"));
            let number = match map[0] {
                1 => half(map, 4),
                2 if metadata && len >= 64 => half(map, 38),
                _ => return Ok(None),
            };
            let start = volume.partitions.iter().find(|partition| partition.0 == number).ok_or(Error::Damaged)?.1;
            disc.partitions.push(Partition::Plain(start * SECTOR as u64));
            if metadata {
                // The file and its copy.
                let partition = disc.partitions.len() - 1;
                let file = [40, 44].into_iter().find_map(|at| {
                    let from = Address { partition: partition as u16, block: word(map, at) };
                    disc.node(self, from).ok().filter(|node| !node.parts.is_empty())
                });
                disc.partitions[partition] = Partition::Metadata(file.ok_or(Error::Damaged)?.parts);
            }
        }
        let root = disc.root;
        if disc.block(self, root, &mut sector)?.1 != 256 {
            return Err(Error::Damaged);
        }
        disc.root = Address::long(&sector, 400);
        Ok(Some(disc))
    }

    /// The descriptors at the start say whether there is UDF.
    fn announced(&mut self, sector: &mut [u8]) -> bool {
        for number in FIRST_DESCRIPTOR..FIRST_DESCRIPTOR + MOST_DESCRIPTORS {
            if self.fill(number * SECTOR as u64, sector).is_err() {
                return false;
            }
            match &sector[1..6] {
                b"NSR02" | b"NSR03" => return true,
                b"CD001" | b"BEA01" | b"BOOT2" | b"CDW02" => {}
                _ => return false,
            }
        }
        false
    }

    fn volume(&mut self, mut at: u64, len: u64) -> Option<Volume> {
        let mut sector = vec![0; SECTOR];
        let mut count = len / SECTOR as u64;
        let mut volume = Volume { partitions: Vec::new(), logical: Vec::new() };
        for _ in 0..MOST_VOLUME_SECTORS {
            if count == 0 || self.fill(at * SECTOR as u64, &mut sector).is_err() {
                break;
            }
            at += 1;
            count -= 1;
            let order = word(&sector, 16);
            match tag(&sector) {
                Some(3) => (count, at) = (word(&sector, 20) / SECTOR as u64, word(&sector, 24)),
                // Of two with the same number, the later one counts.
                Some(5) => {
                    let new = (half(&sector, 22), word(&sector, 188), order);
                    match volume.partitions.iter_mut().find(|partition| partition.0 == new.0) {
                        Some(old) if old.2 <= order => *old = new,
                        Some(_) => {}
                        None => volume.partitions.push(new),
                    }
                }
                Some(6) if volume.logical.is_empty() || word(&volume.logical, 16) <= order => volume.logical = sector.clone(),
                Some(8) => break,
                _ => {}
            }
        }
        (!volume.logical.is_empty() && !volume.partitions.is_empty()).then_some(volume)
    }

    pub(super) fn udf_items(&mut self, disc: &mut Disc, most: usize) -> Result<Vec<Item>> {
        let root = disc.node(self, disc.root)?;
        if root.kind != FOLDER {
            return Err(Error::Damaged);
        }
        let mut items: Vec<Item> = Vec::new();
        let mut folders = vec![(0, root.parts)];
        // A folder that contains itself must not be read forever.
        let mut seen = BTreeSet::from([disc.root]);
        let (mut bytes, mut letters) = (0, 0);
        let mut data = Vec::new();
        let mut next = 0;
        while let Some((parent, parts)) = folders.get_mut(next).map(|(parent, parts)| (*parent, core::mem::take(parts))) {
            next += 1;
            if parts.iter().any(|part| part.start == HOLE || part.start + part.len > self.size) {
                return Err(Error::Damaged);
            }
            let size: u64 = parts.iter().map(|part| part.len).sum();
            bytes += size;
            if bytes > MOST_FOLDER_BYTES {
                return Err(Error::TooLarge);
            }
            let mut names = BTreeSet::new();
            data.clear();
            let (mut read, mut used) = (0, 0);
            loop {
                let entry = &data[used..];
                let (long, extra) = (entry.get(19).map_or(0, |len| *len as usize), half(entry, 36) as usize);
                let len = ENTRY + long + extra;
                let more = (size - read).min(PIECE as u64) as usize;
                if entry.len() < len && more == 0 {
                    break;
                }
                // The bytes that fill up an entry belong to it.
                if entry.len() < len.next_multiple_of(4) && more > 0 {
                    data.drain(..used);
                    used = 0;
                    let old = data.len();
                    data.resize(old + more, 0);
                    if crate::read_file(&mut self.read, &parts, read, &mut data[old..])? != more {
                        return Err(Error::Damaged);
                    }
                    read += more as u64;
                    continue;
                }
                match half(entry, 0) {
                    257 => {}
                    0 => break,
                    _ => return Err(Error::Damaged),
                }
                let flags = entry[18];
                let to = Address::long(entry, 20);
                let name = names::clean(&text(&entry[ENTRY + extra..len]));
                used = (used + len.next_multiple_of(4)).min(data.len());
                // Deleted, or the folder above.
                if flags & 12 != 0 || name.is_empty() || names.contains(&name) {
                    continue;
                }
                let node = disc.node(self, to)?;
                let kind = match node.kind {
                    FOLDER => Kind::Folder,
                    LINK => {
                        let len = node.parts.iter().map(|part| part.len).sum::<u64>().min(MOST_LINK_BYTES);
                        let mut link = vec![0; len as usize];
                        crate::read_file(&mut self.read, &node.parts, 0, &mut link)?;
                        Kind::Link(target(&link))
                    }
                    // Not said, a file, or one for playing without pauses.
                    0 | 5 | 249 => Kind::File(node.parts.clone()),
                    _ => continue,
                };
                letters += name.len() + if let Kind::Link(link) = &kind { link.len() } else { 0 };
                if items.len() >= most || letters > MOST_TEXT {
                    return Err(Error::TooLarge);
                }
                if node.kind == FOLDER && seen.insert(to) {
                    folders.push((items.len() + 1, node.parts));
                }
                names.insert(name.clone());
                items.push(Item { parent, name, kind, modified: node.modified });
            }
        }
        Ok(items)
    }
}
