// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Compound files after [MS-CFB]: a small file system in one file. Office kept
//! DOC, XLS and PPT in it, and still puts DOCX and XLSX files with a password there.
//!
//! Only reads. Every number of the file is checked before it is used, and no
//! stream can be larger than the file itself.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

use alloc::{string::String, vec, vec::Vec};

const MAGIC: &[u8; 8] = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1";
const HEADER: usize = 512;
/// Sector numbers from here on have a special meaning.
const SPECIAL: u32 = 0xFFFF_FFFA;
const END: u32 = 0xFFFF_FFFE;
const NOTHING: u32 = 0xFFFF_FFFF;
/// Streams shorter than this are in the small sectors.
const CUTOFF: usize = 4096;
const SMALL: usize = 64;
const ENTRY: usize = 128;
const MOST_ENTRIES: usize = 100_000;
const MOST_DEPTH: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NotAContainer,
    TooLarge,
    Missing,
    Damaged,
}

struct Stream {
    /// With the names of its folders, separated by "/"
    path: String,
    start: u32,
    size: usize,
}

pub struct Container {
    bytes: Vec<u8>,
    sector: usize,
    /// The sector after each sector
    next: Vec<u32>,
    small_next: Vec<u32>,
    small: Vec<u8>,
    streams: Vec<Stream>,
}

fn n16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn n32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn numbers(bytes: &[u8]) -> impl Iterator<Item = u32> + '_ {
    bytes.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub fn is_container(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

/// The sectors of a chain. One that runs in a circle is an error.
fn chain(next: &[u32], start: u32) -> Result<Vec<u32>, Error> {
    let (mut found, mut at) = (Vec::new(), start);
    while at != END {
        let following = *next.get(at as usize).ok_or(Error::Damaged)?;
        if found.len() == next.len() {
            return Err(Error::Damaged);
        }
        found.push(at);
        at = following;
    }
    Ok(found)
}

impl Container {
    pub fn open(bytes: Vec<u8>) -> Result<Container, Error> {
        if !is_container(&bytes) {
            return Err(Error::NotAContainer);
        }
        if bytes.len() < HEADER {
            return Err(Error::Damaged);
        }
        let head = |at| n32(&bytes, at).ok_or(Error::Damaged);
        let sector = match (n16(&bytes, 26), n16(&bytes, 30)) {
            (Some(3), Some(9)) => 512,
            (Some(4), Some(12)) => 4096,
            _ => return Err(Error::Damaged),
        };
        if n16(&bytes, 32) != Some(6) || head(56)? as usize != CUTOFF {
            return Err(Error::Damaged);
        }
        let (directory, small_table, more) = (head(48)?, head(60)?, head(68)?);
        let mut container = Container { bytes, sector, next: Vec::new(), small_next: Vec::new(), small: Vec::new(), streams: Vec::new() };
        container.read_table(more)?;
        if small_table < SPECIAL {
            container.small_next = numbers(&container.read_chain(small_table, None)?).collect();
        }
        let directory = container.read_chain(directory, None)?;
        container.read_directory(&directory)?;
        Ok(container)
    }

    /// The last sector of a file may be cut short. The rest of it is zero.
    fn sector(&self, number: u32) -> Result<&[u8], Error> {
        let start = (number as usize).checked_add(1).and_then(|n| n.checked_mul(self.sector)).ok_or(Error::Damaged)?;
        let end = start.saturating_add(self.sector).min(self.bytes.len());
        self.bytes.get(start..end).filter(|s| !s.is_empty()).ok_or(Error::Damaged)
    }

    /// The table of sectors is in sectors itself. The header lists the first 109,
    /// a chain of further lists starts at `more`.
    fn read_table(&mut self, mut more: u32) -> Result<(), Error> {
        let most = self.bytes.len() / self.sector + 1;
        let mut tables: Vec<u32> = numbers(&self.bytes[76..HEADER]).filter(|&n| n < SPECIAL).collect();
        let mut lists = 0;
        while more < SPECIAL {
            let list: Vec<u32> = numbers(self.sector(more)?).collect();
            let (last, list) = list.split_last().ok_or(Error::Damaged)?;
            tables.extend(list.iter().filter(|&&n| n < SPECIAL));
            more = *last;
            lists += 1;
            if lists > most || tables.len() > most {
                return Err(Error::Damaged);
            }
        }
        let mut next = Vec::new();
        for table in tables {
            let start = next.len();
            next.extend(numbers(self.sector(table)?));
            next.resize(start + self.sector / 4, NOTHING);
        }
        // Entries behind the end of the file say nothing.
        next.truncate(most);
        self.next = next;
        Ok(())
    }

    fn read_chain(&self, start: u32, size: Option<usize>) -> Result<Vec<u8>, Error> {
        let sectors = chain(&self.next, start)?;
        let mut out = Vec::with_capacity(size.unwrap_or(sectors.len() * self.sector).min(self.bytes.len()));
        for number in sectors {
            let from = out.len();
            out.extend_from_slice(self.sector(number)?);
            out.resize(from + self.sector, 0);
            if size.is_some_and(|size| out.len() >= size) {
                break;
            }
        }
        match size {
            Some(size) if out.len() < size => return Err(Error::Damaged),
            Some(size) => out.truncate(size),
            None => {}
        }
        Ok(out)
    }

    fn read_directory(&mut self, directory: &[u8]) -> Result<(), Error> {
        let count = directory.len() / ENTRY;
        if count > MOST_ENTRIES {
            return Err(Error::TooLarge);
        }
        let root = directory.get(..ENTRY).filter(|root| root[66] == 5).ok_or(Error::Damaged)?;
        let (start, size) = (n32(root, 116).ok_or(Error::Damaged)?, n32(root, 120).ok_or(Error::Damaged)? as usize);
        if start < SPECIAL && size > 0 {
            self.small = self.read_chain(start, Some(size))?;
        }
        let mut seen = vec![false; count];
        seen[0] = true;
        let mut open = vec![(n32(root, 76).ok_or(Error::Damaged)?, String::new(), 0usize)];
        while let Some((number, folder, depth)) = open.pop() {
            if number == NOTHING {
                continue;
            }
            // Each entry has one place in the tree.
            match seen.get_mut(number as usize) {
                Some(seen) if !*seen => *seen = true,
                _ => return Err(Error::Damaged),
            }
            let entry = &directory[number as usize * ENTRY..][..ENTRY];
            let field = |at| n32(entry, at).ok_or(Error::Damaged);
            let length = n16(entry, 64).unwrap_or(0) as usize;
            if !(2..=64).contains(&length) {
                return Err(Error::Damaged);
            }
            let units = entry[..length - 2].chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]));
            let mut path = folder.clone();
            path.extend(char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
            open.push((field(68)?, folder.clone(), depth));
            open.push((field(72)?, folder, depth));
            match entry[66] {
                1 if depth == MOST_DEPTH => return Err(Error::TooLarge),
                1 => {
                    path.push('/');
                    open.push((field(76)?, path, depth + 1));
                }
                2 => {
                    // Files with short sectors may have rubbish in the upper half.
                    let high = if self.sector == 512 { 0 } else { field(124)? };
                    let size = field(120)? as usize;
                    if high != 0 || size > self.bytes.len() {
                        return Err(Error::Damaged);
                    }
                    self.streams.push(Stream { path, start: field(116)?, size });
                }
                _ => return Err(Error::Damaged),
            }
        }
        self.streams.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(())
    }

    /// Paths and sizes of all streams, such as "WordDocument" or "ObjectPool/_1/\u{1}Ole".
    pub fn streams(&self) -> impl Iterator<Item = (&str, usize)> {
        self.streams.iter().map(|s| (s.path.as_str(), s.size))
    }

    /// Names do not differ by case.
    fn find(&self, path: &str) -> Option<&Stream> {
        let same = |s: &&Stream| s.path.chars().flat_map(char::to_uppercase).eq(path.chars().flat_map(char::to_uppercase));
        self.streams.iter().find(|s| s.path == path).or_else(|| self.streams.iter().find(same))
    }

    pub fn has(&self, path: &str) -> bool {
        self.find(path).is_some()
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>, Error> {
        let stream = self.find(path).ok_or(Error::Missing)?;
        if stream.size == 0 {
            return Ok(Vec::new());
        }
        if stream.size >= CUTOFF {
            return self.read_chain(stream.start, Some(stream.size));
        }
        let mut out = Vec::with_capacity(stream.size + SMALL);
        for number in chain(&self.small_next, stream.start)? {
            let from = number as usize * SMALL;
            out.extend_from_slice(self.small.get(from..(from + SMALL).min(self.small.len())).ok_or(Error::Damaged)?);
        }
        if out.len() < stream.size {
            return Err(Error::Damaged);
        }
        out.truncate(stream.size);
        Ok(out)
    }
}
