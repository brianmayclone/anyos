//! Reads only what `logd` added. Once a file is full, `logd` renames
//! `system.log` to `system.log.1` and begins a new one.
use crate::Store;
use alloc::vec::Vec;

/// File 0 is the one that grows, 1 and up are older ones.
pub trait Files {
    /// `None` if it is missing or may not be read.
    fn size(&mut self, number: u32) -> Option<u32>;
    /// Appends up to `most` bytes from `offset`. False if nothing came.
    fn read(&mut self, number: u32, offset: u32, most: usize, out: &mut Vec<u8>) -> bool;
}

const PIECE: usize = 64 * 1024;
/// The first bytes hold the time of the first message.
const HEAD: usize = 64;
/// `logd` keeps four files unless somebody changes that.
const MOST_FILES: u32 = 16;

#[derive(Default)]
pub struct Follower {
    offset: u32,
    head: Vec<u8>,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Nothing,
    New,
    /// The log cannot be read.
    Missing,
}

impl Follower {
    /// Reads all files, the oldest first.
    pub fn start(&mut self, files: &mut dyn Files, store: &mut Store) -> Outcome {
        *self = Follower::default();
        let oldest = (1..MOST_FILES).take_while(|&n| files.size(n).is_some()).last().unwrap_or(0);
        for number in (1..=oldest).rev() {
            copy(files, number, 0, store);
            store.end_of_file();
        }
        match self.poll(files, store) {
            Outcome::Missing if oldest > 0 => Outcome::New,
            other => other,
        }
    }

    pub fn poll(&mut self, files: &mut dyn Files, store: &mut Store) -> Outcome {
        // Missing for a moment while it is renamed.
        let Some(size) = files.size(0) else { return Outcome::Missing };
        if size == self.offset {
            // Another file of the same size is noticed as soon as it grows.
            return Outcome::Nothing;
        }
        let mut head = Vec::new();
        files.read(0, 0, HEAD, &mut head);
        let known = self.head.len().min(head.len());
        if size < self.offset || self.head[..known] != head[..known] {
            // The rest of the former file, if it really is the one before.
            let mut former = Vec::new();
            files.read(1, 0, HEAD, &mut former);
            if !self.head.is_empty() && former.starts_with(&self.head) {
                copy(files, 1, self.offset, store);
            }
            store.end_of_file();
            self.offset = 0;
        }
        self.head = head;
        let read = copy(files, 0, self.offset, store);
        self.offset += read;
        if read > 0 { Outcome::New } else { Outcome::Nothing }
    }
}

fn copy(files: &mut dyn Files, number: u32, from: u32, store: &mut Store) -> u32 {
    let mut piece = Vec::with_capacity(PIECE);
    let mut offset = from;
    while files.read(number, offset, PIECE, &mut piece) && !piece.is_empty() {
        store.feed(&piece);
        offset += piece.len() as u32;
        piece.clear();
    }
    offset - from
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Disk {
        files: Vec<Vec<u8>>,
        read: usize,
    }

    impl Files for Disk {
        fn size(&mut self, number: u32) -> Option<u32> {
            self.files.get(number as usize).map(|f| f.len() as u32)
        }
        fn read(&mut self, number: u32, offset: u32, most: usize, out: &mut Vec<u8>) -> bool {
            let Some(rest) = self.files.get(number as usize).and_then(|f| f.get(offset as usize..)) else { return false };
            out.extend_from_slice(&rest[..rest.len().min(most)]);
            self.read += rest.len().min(most);
            !rest.is_empty()
        }
    }

    fn line(n: u32) -> Vec<u8> {
        format!("[2026-12-31 10:{:02}:{:02}] INFO  a: number {n}\n", n / 60 % 60, n % 60).into_bytes()
    }

    #[test]
    fn every_message_arrives_once_also_when_files_change() {
        let (mut disk, mut store, mut follower) = (Disk { files: vec![line(0)], ..Disk::default() }, Store::default(), Follower::default());
        assert_eq!(follower.start(&mut disk, &mut store), Outcome::New);
        for n in 1..2000 {
            if n % 97 == 0 {
                disk.files.insert(0, Vec::new());
                disk.files.truncate(4);
            }
            disk.files[0].extend(line(n));
            // Not after every message, so some lie in the former file.
            if n % 5 == 0 {
                follower.poll(&mut disk, &mut store);
            }
        }
        follower.poll(&mut disk, &mut store);
        let numbers: Vec<String> = store.records().iter().map(|r| store.text(r).into()).collect();
        assert_eq!(numbers, (0..2000).map(|n| format!("number {n}")).collect::<Vec<_>>());
    }

    #[test]
    fn older_files_come_first_and_nothing_is_read_twice() {
        let mut disk = Disk { files: vec![line(3), line(2), line(1)], ..Disk::default() };
        let (mut store, mut follower) = (Store::default(), Follower::default());
        follower.start(&mut disk, &mut store);
        assert_eq!(store.records().iter().map(|r| store.text(r)).collect::<Vec<_>>(), ["number 1", "number 2", "number 3"]);
        disk.read = 0;
        assert_eq!(follower.poll(&mut disk, &mut store), Outcome::Nothing);
        assert_eq!(disk.read, 0);
    }

    #[test]
    fn no_log_is_no_error() {
        let (mut store, mut follower) = (Store::default(), Follower::default());
        assert_eq!(follower.start(&mut Disk::default(), &mut store), Outcome::Missing);
        assert_eq!(follower.poll(&mut Disk { files: vec![line(1)], ..Disk::default() }, &mut store), Outcome::New);
        assert_eq!(store.len(), 1);
    }
}
