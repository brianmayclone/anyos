// SPDX-License-Identifier: MIT
//! One page: a header, the places of the records in their order, free space
//! and the records themselves, which grow from the end.
//!
//! Header: checksum, number of the page, kind, level, count of records, start
//! of the records, generation. A record: length of the key, length of the data
//! with a mark for data in pages of its own, key, data.
use crate::{checksum::crc32c, Error, Result};
use core::cmp::Ordering;

pub const PAGE: usize = 4096;
pub type Bytes = [u8; PAGE];
pub const HEADER: usize = 24;
const RECORD: usize = 6;
/// The data of a record is the length and the first page of a chain.
pub const CHAINED: u32 = 1 << 31;

pub const TREE: u8 = 1;
pub const CHAIN: u8 = 2;
pub const BITMAP: u8 = 3;
pub const HEAD: u8 = 4;

pub fn get16(b: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([b[at], b[at + 1]]))
}
pub fn get32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
pub fn get64(b: &[u8], at: usize) -> u64 {
    u64::from(get32(b, at)) | u64::from(get32(b, at + 4)) << 32
}
pub fn put16(b: &mut [u8], at: usize, v: usize) {
    b[at..at + 2].copy_from_slice(&(v as u16).to_le_bytes());
}
pub fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}
pub fn put64(b: &mut [u8], at: usize, v: u64) {
    b[at..at + 8].copy_from_slice(&v.to_le_bytes());
}

pub fn format(b: &mut Bytes, number: u32, kind: u8, level: u8, generation: u64) {
    b.fill(0);
    put32(b, 4, number);
    b[8] = kind;
    b[9] = level;
    put16(b, 12, PAGE);
    put64(b, 16, generation);
}
pub fn number(b: &Bytes) -> u32 { get32(b, 4) }
pub fn kind(b: &Bytes) -> u8 { b[8] }
pub fn level(b: &Bytes) -> u8 { b[9] }
pub fn generation(b: &Bytes) -> u64 { get64(b, 16) }
pub fn seal(b: &mut Bytes) {
    let sum = crc32c(&b[4..]);
    put32(b, 0, sum);
}

/// Every page from the disk goes through here. Afterwards all places and
/// lengths in it can be used without another check.
pub fn check(b: &Bytes, expected: u32) -> Result<()> {
    if get32(b, 0) != crc32c(&b[4..]) || number(b) != expected {
        return Err(Error::Damaged);
    }
    if kind(b) != TREE {
        return Ok(());
    }
    let (n, start) = (count(b), get16(b, 12));
    let slots = HEADER + 2 * n;
    if slots > start || start > PAGE || level(b) > 16 || (level(b) > 0 && n == 0) {
        return Err(Error::Damaged);
    }
    let mut total = 0;
    for i in 0..n {
        let at = get16(b, HEADER + 2 * i);
        if at < start || at + RECORD > PAGE {
            return Err(Error::Damaged);
        }
        let size = RECORD + get16(b, at) + stored(get32(b, at + 2));
        total += size;
        if at + size > PAGE || (level(b) > 0 && (get32(b, at + 2) as usize != LINK || (i == 0 && get16(b, at) != 0))) || (i > 0 && key(b, i - 1) >= key(b, i)) {
            return Err(Error::Damaged);
        }
    }
    // Records that share bytes would make the page overflow when it is packed.
    if slots + total > PAGE { Err(Error::Damaged) } else { Ok(()) }
}

/// Bytes that data of this length takes inside the page
fn stored(length: u32) -> usize {
    if length & CHAINED != 0 { 8 } else { length as usize }
}
pub fn count(b: &Bytes) -> usize { get16(b, 10) }
pub fn key(b: &Bytes, i: usize) -> &[u8] {
    let at = get16(b, HEADER + 2 * i);
    &b[at + RECORD..at + RECORD + get16(b, at)]
}
/// Length word and the bytes inside the page
pub fn data(b: &Bytes, i: usize) -> (u32, &[u8]) {
    let at = get16(b, HEADER + 2 * i);
    let (length, from) = (get32(b, at + 2), at + RECORD + get16(b, at));
    (length, &b[from..from + stored(length)])
}
/// A branch names each page below it and its age, so that an old page in the
/// same place does not pass for the right one.
pub const LINK: usize = 8;
pub fn link(page: u32, generation: u64) -> [u8; LINK] {
    let mut out = [0; LINK];
    put32(&mut out, 0, page);
    put32(&mut out, 4, generation as u32);
    out
}
pub fn child(b: &Bytes, i: usize) -> (u32, u32) {
    let link = data(b, i).1;
    (get32(link, 0), get32(link, 4))
}
pub fn set_child(b: &mut Bytes, i: usize, link: &[u8; LINK]) {
    let at = get16(b, HEADER + 2 * i);
    let from = at + RECORD + get16(b, at);
    b[from..from + LINK].copy_from_slice(link);
}
/// The page below a branch where the key belongs. The first one takes
/// everything that is smaller than the second key; its own key is empty.
pub fn below(b: &Bytes, wanted: &[u8]) -> usize {
    find(b, wanted).unwrap_or_else(|i| i.saturating_sub(1))
}

/// Where the key is, or where it belongs
pub fn find(b: &Bytes, wanted: &[u8]) -> core::result::Result<usize, usize> {
    let (mut low, mut high) = (0, count(b));
    while low < high {
        let middle = (low + high) / 2;
        match key(b, middle).cmp(wanted) {
            Ordering::Less => low = middle + 1,
            Ordering::Greater => high = middle,
            Ordering::Equal => return Ok(middle),
        }
    }
    Err(low)
}

pub fn used(b: &Bytes) -> usize {
    (0..count(b)).map(|i| 2 + RECORD + key(b, i).len() + data(b, i).1.len()).sum()
}
pub fn room(b: &Bytes) -> usize { PAGE - HEADER - used(b) }
pub fn needs(key: usize, inside: usize) -> usize { 2 + RECORD + key + inside }

/// Puts a record at place `i`. False if the page has no room for it.
pub fn insert(b: &mut Bytes, i: usize, key: &[u8], length: u32, inside: &[u8]) -> bool {
    debug_assert_eq!(stored(length), inside.len());
    let (n, size) = (count(b), RECORD + key.len() + inside.len());
    if HEADER + used(b) + 2 + size > PAGE {
        return false;
    }
    if HEADER + 2 * n + 2 + size > get16(b, 12) {
        pack(b);
    }
    let at = get16(b, 12) - size;
    put16(b, at, key.len());
    put32(b, at + 2, length);
    b[at + RECORD..at + RECORD + key.len()].copy_from_slice(key);
    b[at + RECORD + key.len()..at + size].copy_from_slice(inside);
    b.copy_within(HEADER + 2 * i..HEADER + 2 * n, HEADER + 2 * i + 2);
    put16(b, HEADER + 2 * i, at);
    put16(b, 10, n + 1);
    put16(b, 12, at);
    true
}
pub fn remove(b: &mut Bytes, i: usize) {
    let n = count(b);
    b.copy_within(HEADER + 2 * i + 2..HEADER + 2 * n, HEADER + 2 * i);
    put16(b, 10, n - 1);
}
/// Brings the free space together.
fn pack(b: &mut Bytes) {
    let old = *b;
    let mut at = PAGE;
    for i in 0..count(&old) {
        let from = get16(&old, HEADER + 2 * i);
        let size = RECORD + key(&old, i).len() + data(&old, i).1.len();
        at -= size;
        b[at..at + size].copy_from_slice(&old[from..from + size]);
        put16(b, HEADER + 2 * i, at);
    }
    put16(b, 12, at);
}
