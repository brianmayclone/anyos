//! A new index out of the old one and what has changed since.
//!
//! Only the words of new and changed files are in memory. Those of all other
//! files are copied over from the old index block by block.

use crate::format::{files_of, put_varint, Footer, Index, Record, Sink, Source, State, Sum, Words, BLOCK_WORDS};
use alloc::{collections::BTreeMap, string::String, vec, vec::Vec};

const GONE: u32 = u32::MAX;

#[derive(Default)]
pub struct Builder {
    records: Vec<Record>,
    paths: String,
    words: BTreeMap<String, Vec<u32>>,
    /// Estimated memory of `words`
    bytes: usize,
    /// Old number of a file and its new one
    kept: Vec<(u32, u32)>,
}

impl Builder {
    /// Take a file or folder. Returns its number.
    pub fn add(&mut self, path: &str, size: u64, time: u32, kind: u8, state: State) -> Option<u32> {
        let record = Record {
            path: self.paths.len().try_into().ok()?,
            size,
            time,
            length: path.len().try_into().ok()?,
            kind,
            state,
        };
        self.paths.push_str(path);
        self.records.push(record);
        Some(self.records.len() as u32 - 1)
    }

    /// The words of file `new` are those of `old` in the index before.
    pub fn keep(&mut self, new: u32, old: u32) {
        self.kept.push((old, new));
    }

    /// The content of the latest file was read.
    pub fn add_words(&mut self, file: u32, words: Vec<String>) {
        if let Some(record) = self.records.get_mut(file as usize) {
            record.state = State::Read;
        }
        for word in words {
            self.bytes += 6;
            match self.words.get_mut(&word) {
                Some(files) => files.push(file),
                None => {
                    self.bytes += 64 + word.len();
                    self.words.insert(word, vec![file]);
                }
            }
        }
    }

    pub fn memory(&self) -> usize {
        self.bytes
    }

    pub fn files(&self) -> usize {
        self.records.len()
    }

    /// Write the index. False if the sink refuses or the old one is damaged.
    pub fn finish<S: Source>(mut self, old: Option<&Index<S>>, sink: &mut impl Sink) -> bool {
        let mut new_number = vec![GONE; old.map_or(0, |o| o.records.len())];
        for (old, new) in core::mem::take(&mut self.kept) {
            if let Some(number) = new_number.get_mut(old as usize) {
                *number = new;
            }
        }
        let mut out = Out { sink, sum: Sum::new(), at: 0, buf: Vec::new(), ok: true };
        for record in &self.records {
            out.put(&record.bytes());
        }
        let paths = out.at;
        out.put(self.paths.as_bytes());
        let mut blocks = Blocks { start: out.at, heads: Vec::new(), count: 0, words: 0, list: Vec::new() };

        let mut fresh = core::mem::take(&mut self.words).into_iter().peekable();
        let mut files = Vec::new();
        for i in 0..old.map_or(0, |o| o.heads.len()) {
            let Some(data) = old.and_then(|o| o.block(i)) else { return false };
            for (word, list) in Words::new(&data) {
                while let Some((word, mut list)) = fresh.next_if(|f| f.0.as_str() < word) {
                    blocks.put(&mut out, &word, &mut list);
                }
                files.clear();
                files.extend(files_of(list).filter_map(|n| new_number.get(n as usize).copied()).filter(|&n| n != GONE));
                if let Some((_, list)) = fresh.next_if(|f| f.0 == word) {
                    files.extend(list);
                }
                blocks.put(&mut out, word, &mut files);
            }
        }
        for (word, mut list) in fresh {
            blocks.put(&mut out, &word, &mut list);
        }
        let heads = out.at;
        out.put(&blocks.heads);
        out.flush();
        let footer = Footer {
            files: self.records.len() as u32,
            paths,
            blocks: blocks.start,
            heads,
            block_count: blocks.count,
            sum: out.sum.0,
        };
        out.ok && out.sink.write(&footer.bytes())
    }
}

struct Blocks {
    start: u32,
    heads: Vec<u8>,
    count: u32,
    /// Words in the block that is being written
    words: usize,
    list: Vec<u8>,
}

impl Blocks {
    fn put<S: Sink>(&mut self, out: &mut Out<S>, word: &str, files: &mut Vec<u32>) {
        if files.is_empty() {
            return;
        }
        files.sort_unstable();
        files.dedup();
        if self.words % BLOCK_WORDS == 0 {
            self.heads.push(word.len() as u8);
            self.heads.extend_from_slice(word.as_bytes());
            self.heads.extend_from_slice(&out.at.to_le_bytes());
            self.count += 1;
        }
        self.words += 1;
        self.list.clear();
        let mut last = 0;
        for &file in files.iter() {
            put_varint(&mut self.list, file - last);
            last = file;
        }
        let mut head = vec![word.len() as u8];
        head.extend_from_slice(word.as_bytes());
        put_varint(&mut head, self.list.len() as u32);
        out.put(&head);
        out.put(&self.list);
    }
}

/// Collects small pieces into large writes.
struct Out<'a, S> {
    sink: &'a mut S,
    sum: Sum,
    at: u32,
    buf: Vec<u8>,
    ok: bool,
}

impl<S: Sink> Out<'_, S> {
    fn put(&mut self, data: &[u8]) {
        for part in data.chunks(64 << 10) {
            self.buf.extend_from_slice(part);
            match self.at.checked_add(part.len() as u32) {
                Some(at) => self.at = at,
                None => self.ok = false,
            }
            if self.buf.len() >= 64 << 10 {
                self.flush();
            }
        }
    }

    fn flush(&mut self) {
        self.sum.add(&self.buf);
        self.ok = self.ok && (self.buf.is_empty() || self.sink.write(&self.buf));
        self.buf.clear();
    }
}
