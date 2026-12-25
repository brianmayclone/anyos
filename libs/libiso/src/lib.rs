//! Reads the folders of a CD, DVD or Blu-ray image: ISO 9660, with the long
//! names of Rock Ridge or Joliet, and UDF.
//!
//! The image can come from anywhere, so nothing in it is trusted: every
//! position is checked against the size, and memory, folders and records are
//! limited. A damaged image gives an error, never a panic or an endless loop.
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;

mod links;
mod names;
mod udf;

use alloc::{collections::BTreeSet, string::String, vec, vec::Vec};
use names::Extras;

/// Descriptors and folders come in sectors of this size. No record crosses one.
const SECTOR: usize = 2048;
const FIRST_DESCRIPTOR: u64 = 16;
const MOST_DESCRIPTORS: u64 = 64;
/// Folders are read in pieces of this size.
const PIECE: usize = 16 * SECTOR;
/// All folders of an image together.
const MOST_FOLDER_BYTES: u64 = 64 << 20;
/// All names and link targets of an image together.
const MOST_TEXT: usize = 16 << 20;
/// Large files have one record for each 4 GiB.
const MOST_PARTS: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// This is no image with ISO 9660 or a supported kind of UDF.
    Unknown,
    /// The image contradicts itself or ends too early.
    Damaged,
    /// More files, names or folders than allowed.
    TooLarge,
}

pub type Result<T> = core::result::Result<T, Error>;

/// Start of a part that is not stored in the image. It reads as zeros.
pub const HOLE: u64 = u64::MAX;

/// Consecutive bytes of the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub start: u64,
    pub len: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File(Vec<Part>),
    /// To a folder, or to something that is not in the image. A link to a file
    /// in the image appears as that file.
    Link(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// 0 is the top folder, n the item before it with index n - 1.
    pub parent: usize,
    pub name: String,
    pub kind: Kind,
    /// Seconds since 1970.
    pub modified: u32,
}

impl Item {
    pub fn size(&self) -> u64 {
        match &self.kind {
            Kind::File(parts) => parts.iter().map(|part| part.len).sum(),
            _ => 0,
        }
    }
}

#[derive(Debug)]
pub struct Index {
    pub label: String,
    /// A folder always comes before its content. Names are unique in a folder.
    pub items: Vec<Item>,
}

/// Where the names of an image come from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Plain,
    Joliet,
    /// With the number of bytes to skip before the entries of each record.
    RockRidge(usize),
}

struct Tree {
    label: String,
    block: u64,
    root: Part,
}

struct Reader<F> {
    read: F,
    size: u64,
}

fn half(data: &[u8], at: usize) -> u64 {
    data.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as u64)
}

fn word(data: &[u8], at: usize) -> u64 {
    data.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u64)
}

/// Read the folders of an image with at most `most` files and folders. `read`
/// fills the whole buffer from a position or returns false.
pub fn index(read: impl FnMut(u64, &mut [u8]) -> bool, size: u64, most: usize) -> Result<Index> {
    let mut reader = Reader { read, size };
    let plain = reader.tree();
    // Often only UDF has all files, and the other part just says so. Images
    // with Rock Ridge are complete, and have the names and links of Unix.
    let disc = if matches!(plain, Ok((_, Style::RockRidge(_)))) { None } else { reader.disc()? };
    let (label, mut items) = match disc {
        Some(mut disc) => {
            let items = reader.udf_items(&mut disc, most)?;
            (disc.label, items)
        }
        None => {
            let (tree, style) = plain?;
            let items = reader.items(&tree, style, most)?;
            (tree.label, items)
        }
    };
    links::follow(&mut items);
    Ok(Index { label, items })
}

/// Read from a file. Returns the number of bytes, 0 behind its end.
pub fn read_file(
    mut read: impl FnMut(u64, &mut [u8]) -> bool,
    parts: &[Part],
    mut offset: u64,
    buf: &mut [u8],
) -> Result<usize> {
    let mut done = 0;
    for part in parts {
        if done == buf.len() {
            break;
        }
        if offset >= part.len {
            offset -= part.len;
            continue;
        }
        let count = (part.len - offset).min((buf.len() - done) as u64) as usize;
        let piece = &mut buf[done..done + count];
        if part.start == HOLE {
            piece.fill(0);
        } else if !read(part.start.checked_add(offset).ok_or(Error::Damaged)?, piece) {
            return Err(Error::Damaged);
        }
        done += count;
        offset = 0;
    }
    Ok(done)
}

impl<F: FnMut(u64, &mut [u8]) -> bool> Reader<F> {
    fn fill(&mut self, at: u64, buf: &mut [u8]) -> Result<()> {
        let end = at.checked_add(buf.len() as u64).ok_or(Error::Damaged)?;
        if end > self.size || !(self.read)(at, buf) {
            return Err(Error::Damaged);
        }
        Ok(())
    }

    /// The best of the folder trees that the image offers.
    fn tree(&mut self) -> Result<(Tree, Style)> {
        let mut sector = vec![0; SECTOR];
        let (mut primary, mut joliet) = (None, None);
        for number in FIRST_DESCRIPTOR..FIRST_DESCRIPTOR + MOST_DESCRIPTORS {
            let known = primary.is_some();
            if self.fill(number * SECTOR as u64, &mut sector).is_err() || &sector[1..6] != b"CD001" {
                if known {
                    break;
                }
                return Err(Error::Unknown);
            }
            match sector[0] {
                1 if !known => primary = Some(descriptor(&sector, false)?),
                2 if joliet.is_none() && matches!(&sector[88..91], b"%/@" | b"%/C" | b"%/E") => {
                    joliet = descriptor(&sector, true).ok();
                }
                255 => break,
                _ => {}
            }
        }
        let primary: Tree = primary.ok_or(Error::Unknown)?;
        if let Some(skip) = self.rock_ridge(&primary)? {
            return Ok((primary, Style::RockRidge(skip)));
        }
        Ok(match joliet {
            Some(tree) => (tree, Style::Joliet),
            None => (primary, Style::Plain),
        })
    }

    /// The first record of the top folder tells whether there are entries of
    /// Rock Ridge, and how many bytes come before them in the other records.
    fn rock_ridge(&mut self, tree: &Tree) -> Result<Option<usize>> {
        let mut sector = vec![0; SECTOR];
        self.fill(tree.root.start, &mut sector)?;
        let len = sector[0] as usize;
        Ok(match sector.get(34..len) {
            Some([b'S', b'P', 7, _, 0xBE, 0xEF, skip, ..]) => Some(*skip as usize),
            _ => None,
        })
    }

    fn items(&mut self, tree: &Tree, style: Style, most: usize) -> Result<Vec<Item>> {
        let mut items: Vec<Item> = Vec::new();
        let mut folders = vec![(0, tree.root)];
        // A folder that contains itself must not be read forever.
        let mut seen = BTreeSet::from([tree.root.start]);
        let (mut bytes, mut text) = (0, 0);
        let mut piece = vec![0; PIECE];
        let mut next = 0;
        while let Some(&(parent, folder)) = folders.get(next) {
            next += 1;
            if folder.start + folder.len > self.size {
                return Err(Error::Damaged);
            }
            bytes += folder.len;
            if bytes > MOST_FOLDER_BYTES {
                return Err(Error::TooLarge);
            }
            let mut names = BTreeSet::new();
            // The file whose next record continues it.
            let mut open: Option<(usize, Vec<u8>)> = None;
            let mut at = 0;
            while at < folder.len {
                let count = (folder.len - at).min(PIECE as u64) as usize;
                self.fill(folder.start + at, &mut piece[..count])?;
                at += count as u64;
                for sector in piece[..count].chunks(SECTOR) {
                    let mut rest = sector;
                    while let Some(&len) = rest.first().filter(|len| **len != 0) {
                        let (record, after) = rest.split_at_checked(len as usize).ok_or(Error::Damaged)?;
                        rest = after;
                        let name_len = *record.get(32).ok_or(Error::Damaged)? as usize;
                        let raw = record.get(33..33 + name_len).ok_or(Error::Damaged)?;
                        let flags = record[25];
                        // The folder itself, the one above, and hidden extras of a file.
                        if matches!(raw, [] | [0] | [1]) || flags & 4 != 0 {
                            continue;
                        }
                        let part = part(record, tree.block);
                        let more = flags & 0x80 != 0;
                        if let Some((item, name)) = open.take() {
                            if name == raw {
                                if let Kind::File(parts) = &mut items[item].kind {
                                    if parts.len() >= MOST_PARTS {
                                        return Err(Error::TooLarge);
                                    }
                                    parts.push(part);
                                }
                                if more {
                                    open = Some((item, name));
                                }
                                continue;
                            }
                        }
                        let extras = match style {
                            Style::RockRidge(skip) => {
                                let start = 33 + name_len + (name_len + 1) % 2 + skip;
                                self.extras(record.get(start..).unwrap_or(&[]), tree.block)
                            }
                            _ => Extras::default(),
                        };
                        if extras.moved {
                            continue;
                        }
                        let name = match style {
                            Style::Joliet => names::joliet(raw),
                            _ if !extras.name.is_empty() => names::clean(&String::from_utf8_lossy(&extras.name)),
                            _ => names::plain(raw),
                        };
                        if name.is_empty() || !names.insert(name.clone()) {
                            continue;
                        }
                        text += name.len() + extras.link.len();
                        if items.len() >= most || text > MOST_TEXT {
                            return Err(Error::TooLarge);
                        }
                        let moved_here = extras.child.map(|block| block * tree.block);
                        let kind = if flags & 2 != 0 || moved_here.is_some() {
                            let folder = match moved_here {
                                Some(start) => self.own_size(start)?,
                                None => part,
                            };
                            if seen.insert(folder.start) {
                                folders.push((items.len() + 1, folder));
                            }
                            Kind::Folder
                        } else if !extras.link.is_empty() {
                            Kind::Link(String::from_utf8_lossy(&extras.link).into_owned())
                        } else {
                            if more {
                                open = Some((items.len(), raw.to_vec()));
                            }
                            Kind::File(if part.len == 0 { Vec::new() } else { vec![part] })
                        };
                        items.push(Item { parent, name, kind, modified: names::seconds(&record[18..25]) });
                    }
                }
            }
        }
        Ok(items)
    }

    /// A folder that was moved to another place only tells its size itself.
    fn own_size(&mut self, start: u64) -> Result<Part> {
        let mut record = [0; 34];
        self.fill(start, &mut record)?;
        Ok(Part { start, len: word(&record, 10) })
    }

    /// The entries behind the name of a record, and those they refer to.
    /// Damaged entries are left out, the file then has its short name.
    fn extras(&mut self, first: &[u8], block: u64) -> Extras {
        let mut extras = Extras::default();
        let mut next = extras.add(first);
        let mut area = Vec::new();
        for _ in 0..16 {
            let Some((at, offset, len)) = next else { break };
            if len > SECTOR as u64 {
                break;
            }
            area.resize(len as usize, 0);
            if self.fill(at * block + offset, &mut area).is_err() {
                break;
            }
            next = extras.add(&area);
        }
        extras
    }
}

/// The content of a record, behind its additional attributes.
fn part(record: &[u8], block: u64) -> Part {
    Part { start: (word(record, 2) + record[1] as u64) * block, len: word(record, 10) }
}

fn descriptor(sector: &[u8], joliet: bool) -> Result<Tree> {
    let block = half(sector, 128);
    if !matches!(block, 512 | 1024 | 2048) {
        return Err(Error::Damaged);
    }
    let root = part(&sector[156..190], block);
    if root.len == 0 {
        return Err(Error::Damaged);
    }
    let label = &sector[40..72];
    let label = if joliet { names::wide(label) } else { String::from_utf8_lossy(label).into_owned() };
    Ok(Tree { label: String::from(label.trim_matches(['\0', ' '])), block, root })
}
