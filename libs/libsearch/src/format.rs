//! Layout of the index file, all numbers little endian. Sizes and
//! differences in blocks are varints.
//!
//! ```text
//! records   one per file: path offset u32, size u64, time u32, path length
//!           u16, kind u8, state u8
//! paths     one after the other
//! blocks    up to 64 words in order: length u8, word, size of the list, and the
//!           numbers of the files, each as the difference to the one before
//! heads     first word of each block: length u8, word, offset u32
//! footer    see `Footer`
//! ```

use alloc::{string::String, vec, vec::Vec};

pub const RECORD: usize = 20;
pub const FOOTER: usize = 48;
pub const BLOCK_WORDS: usize = 64;
const MAGIC: &[u8; 8] = b"anySrch2";
/// No index comes near this. It keeps a damaged file from taking all memory.
const MOST_IN_MEMORY: u32 = 64 << 20;

pub trait Source {
    fn len(&self) -> u32;
    /// Fill the whole buffer or return false.
    fn read(&self, offset: u32, buf: &mut [u8]) -> bool;
}

pub trait Sink {
    fn write(&mut self, data: &[u8]) -> bool;
}

/// Whether the words of a file are in the index.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// Only the name counts.
    Name = 0,
    Read = 1,
    /// The content follows in a later round.
    Waiting = 2,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Record {
    pub path: u32,
    pub size: u64,
    pub time: u32,
    pub length: u16,
    pub kind: u8,
    pub state: State,
}

impl Record {
    pub fn bytes(&self) -> [u8; RECORD] {
        let mut b = [0; RECORD];
        b[..4].copy_from_slice(&self.path.to_le_bytes());
        b[4..12].copy_from_slice(&self.size.to_le_bytes());
        b[12..16].copy_from_slice(&self.time.to_le_bytes());
        b[16..18].copy_from_slice(&self.length.to_le_bytes());
        b[18] = self.kind;
        b[19] = self.state as u8;
        b
    }

    fn from(b: &[u8]) -> Self {
        Record {
            path: number(b, 0),
            size: u64::from(number(b, 4)) | u64::from(number(b, 8)) << 32,
            time: number(b, 12),
            length: u16::from_le_bytes([b[16], b[17]]),
            kind: b[18],
            state: match b[19] {
                1 => State::Read,
                2 => State::Waiting,
                _ => State::Name,
            },
        }
    }
}

pub(crate) fn number(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

pub fn put_varint(out: &mut Vec<u8>, mut n: u32) {
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

pub fn varint(data: &[u8], at: &mut usize) -> Option<u32> {
    let mut n = 0u32;
    for shift in [0, 7, 14, 21, 28] {
        let b = *data.get(*at)?;
        *at += 1;
        n |= u32::from(b & 0x7f) << shift;
        if b < 0x80 {
            return Some(n);
        }
    }
    None
}

/// Checksum over all that comes before the footer (FNV-1a).
#[derive(Clone, Copy)]
pub struct Sum(pub u64);

impl Sum {
    pub fn new() -> Self {
        Sum(0xcbf2_9ce4_8422_2325)
    }
    pub fn add(&mut self, data: &[u8]) {
        for &b in data {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Footer {
    pub files: u32,
    pub paths: u32,
    pub blocks: u32,
    pub heads: u32,
    pub block_count: u32,
    pub sum: u64,
}

impl Footer {
    pub fn bytes(&self) -> [u8; FOOTER] {
        let mut b = [0; FOOTER];
        b[..8].copy_from_slice(MAGIC);
        for (i, n) in [self.files, self.paths, self.blocks, self.heads, self.block_count].iter().enumerate() {
            b[8 + 4 * i..12 + 4 * i].copy_from_slice(&n.to_le_bytes());
        }
        b[28..36].copy_from_slice(&self.sum.to_le_bytes());
        let mut own = Sum::new();
        own.add(&b[..40]);
        b[40..].copy_from_slice(&own.0.to_le_bytes());
        b
    }
}

/// An open index. Records, paths and heads are in memory, words are read
/// from the file when somebody asks.
pub struct Index<S> {
    pub source: S,
    pub footer: Footer,
    pub records: Vec<Record>,
    paths: String,
    /// First word of a block and where the block starts.
    pub(crate) heads: Vec<(String, u32)>,
}

impl<S: Source> Index<S> {
    pub fn open(source: S) -> Option<Self> {
        let end = source.len().checked_sub(FOOTER as u32)?;
        let mut b = [0u8; FOOTER];
        if !source.read(end, &mut b) {
            return None;
        }
        let footer = Footer {
            files: number(&b, 8),
            paths: number(&b, 12),
            blocks: number(&b, 16),
            heads: number(&b, 20),
            block_count: number(&b, 24),
            sum: u64::from_le_bytes(b[28..36].try_into().ok()?),
        };
        let sizes = footer.files.checked_mul(RECORD as u32) == Some(footer.paths)
            && footer.paths <= footer.blocks
            && footer.blocks <= footer.heads
            && footer.heads <= end
            && footer.blocks <= MOST_IN_MEMORY
            && end - footer.heads <= MOST_IN_MEMORY;
        if footer.bytes() != b || !sizes {
            return None;
        }
        let part = |from: u32, to: u32| {
            let mut data = vec![0u8; (to - from) as usize];
            source.read(from, &mut data).then_some(data)
        };
        let paths = String::from_utf8(part(footer.paths, footer.blocks)?).ok()?;
        let records: Vec<Record> = part(0, footer.paths)?.chunks_exact(RECORD).map(Record::from).collect();
        let inside = |r: &Record| paths.get(r.path as usize..r.path as usize + r.length as usize).is_some();
        if !records.iter().all(inside) {
            return None;
        }
        let data = part(footer.heads, end)?;
        let mut heads = Vec::new();
        let mut at = 0;
        while at < data.len() {
            let length = data[at] as usize;
            let word = core::str::from_utf8(data.get(at + 1..at + 1 + length)?).ok()?;
            let offset = data.get(at + 1 + length..at + 5 + length)?;
            heads.push((String::from(word), number(offset, 0)));
            at += 5 + length;
        }
        let ordered = heads.windows(2).all(|w| w[0].1 < w[1].1 && w[0].0 < w[1].0);
        let bounded = heads.iter().all(|h| h.1 >= footer.blocks && h.1 < footer.heads);
        (heads.len() == footer.block_count as usize && ordered && bounded)
            .then_some(Index { source, footer, records, paths, heads })
    }

    pub fn path(&self, file: usize) -> &str {
        let r = &self.records[file];
        &self.paths[r.path as usize..r.path as usize + r.length as usize]
    }

    pub(crate) fn block(&self, i: usize) -> Option<Vec<u8>> {
        let start = self.heads.get(i)?.1;
        let end = self.heads.get(i + 1).map_or(self.footer.heads, |h| h.1);
        let length = end - start;
        if length > MOST_IN_MEMORY {
            return None;
        }
        let mut data = vec![0u8; length as usize];
        self.source.read(start, &mut data).then_some(data)
    }

    /// Whether the file is whole. Reads all of it, `rest` is called between.
    pub fn is_whole(&self, mut rest: impl FnMut()) -> bool {
        let end = self.source.len() - FOOTER as u32;
        let mut sum = Sum::new();
        let mut buf = vec![0u8; 64 << 10];
        let mut at = 0;
        while at < end {
            let n = (end - at).min(buf.len() as u32) as usize;
            if !self.source.read(at, &mut buf[..n]) {
                return false;
            }
            sum.add(&buf[..n]);
            at += n as u32;
            rest();
        }
        sum.0 == self.footer.sum
    }
}

/// Words of a block with the files they are in, not unpacked.
pub(crate) struct Words<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Words<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Words { data, at: 0 }
    }
}

impl<'a> Iterator for Words<'a> {
    type Item = (&'a str, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let length = *self.data.get(self.at)? as usize;
        let word = core::str::from_utf8(self.data.get(self.at + 1..self.at + 1 + length)?).ok()?;
        self.at += 1 + length;
        let bytes = varint(self.data, &mut self.at)? as usize;
        let files = self.data.get(self.at..self.at.checked_add(bytes)?)?;
        self.at += bytes;
        Some((word, files))
    }
}

/// The numbers of the files of a word.
pub(crate) fn files_of(data: &[u8]) -> impl Iterator<Item = u32> + '_ {
    let (mut at, mut last) = (0, 0u32);
    core::iter::from_fn(move || {
        last = last.checked_add(varint(data, &mut at)?)?;
        Some(last)
    })
}
