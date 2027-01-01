// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Small files that would take the memory or the stack of a large machine.

use libdocument::{Document, Loss};
use libmsdoc::{read, Error};

fn put(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// A container with these streams, each of at least 4096 bytes
fn container(streams: &[(&str, &[u8])]) -> Vec<u8> {
    const END: u32 = 0xFFFF_FFFE;
    let mut body = vec![0u8; 512];
    let mut chain = vec![END];
    for (n, (name, stream)) in [("Root Entry", &[][..])].iter().chain(streams).enumerate() {
        let entry = n * 128;
        for (k, unit) in name.encode_utf16().enumerate() {
            body[entry + 2 * k] = unit as u8;
        }
        body[entry + 64] = 2 * name.len() as u8 + 2;
        (body[entry + 66], body[entry + 67]) = (if n == 0 { 5 } else { 2 }, 1);
        put(&mut body, entry + 68, u32::MAX);
        put(&mut body, entry + 72, if n > 0 && n < streams.len() { n as u32 + 1 } else { u32::MAX });
        put(&mut body, entry + 76, if n == 0 { 1 } else { u32::MAX });
        put(&mut body, entry + 116, if n == 0 { END } else { chain.len() as u32 });
        if n > 0 {
            let size = stream.len().max(4096);
            put(&mut body, entry + 120, size as u32);
            let count = size.div_ceil(512);
            chain.extend((1..count).map(|k| chain.len() as u32 + k as u32).collect::<Vec<_>>());
            chain.push(END);
            let start = body.len();
            body.extend(*stream);
            body.resize(start + count * 512, 0);
        }
    }
    let first = chain.len();
    let sectors = (1..109).find(|n| n * 128 >= first + n).unwrap();
    chain.resize(first + sectors, 0xFFFF_FFFD);
    chain.resize(sectors * 128, u32::MAX);
    chain.iter().for_each(|next| body.extend(next.to_le_bytes()));
    let mut file = vec![0u8; 512];
    file[..8].copy_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
    for (at, value) in [(24, 0x3E), (26, 3), (28, 0xFE), (29, 0xFF), (30, 9), (32, 6)] {
        file[at] = value;
    }
    for (at, value) in [(44, sectors as u32), (56, 4096), (60, END), (68, END)] {
        put(&mut file, at, value);
    }
    for n in 0..109 {
        put(&mut file, 76 + 4 * n, if n < sectors { (first + n) as u32 } else { u32::MAX });
    }
    file.extend(body);
    file
}

struct Word {
    main: Vec<u8>,
    table: Vec<u8>,
}

impl Word {
    /// The sizes of the text and of its footnotes
    fn new(text: u32, notes: u32) -> Word {
        let mut main = vec![0u8; 2048];
        for (at, value) in [(0, 0xEC), (1, 0xA5), (2, 0xC1), (32, 14), (62, 22), (152, 93)] {
            main[at] = value;
        }
        put(&mut main, 64 + 12, text);
        put(&mut main, 64 + 16, notes);
        Word { main, table: Vec::new() }
    }

    fn part(&mut self, number: usize, bytes: &[u8]) {
        put(&mut self.main, 154 + 8 * number, self.table.len() as u32);
        put(&mut self.main, 158 + 8 * number, bytes.len() as u32);
        self.table.extend(bytes);
    }

    /// Pieces of so many letters, all with the bytes after the head
    fn pieces(&mut self, count: usize, letters: u32) {
        let mut bytes = vec![2u8, 0, 0, 0, 0];
        (0..=count as u32).for_each(|n| bytes.extend((n * letters).to_le_bytes()));
        for _ in 0..count {
            bytes.extend([0, 0]);
            bytes.extend((0x4000_0000u32 | 2048 * 2).to_le_bytes());
            bytes.extend([0, 0]);
        }
        self.part(33, &bytes);
    }

    fn read(self) -> Result<Document, Error> {
        read(&container(&[("0Table", &self.table), ("WordDocument", &self.main)]))
    }
}

fn places(places: impl Iterator<Item = u32>, data: usize) -> Vec<u8> {
    let mut bytes: Vec<u8> = places.flat_map(u32::to_le_bytes).collect();
    bytes.resize(bytes.len() + data, 1);
    bytes
}

/// Each footnote has the mark of the next one in its text.
#[test]
fn notes_in_notes_end() {
    for count in [2, 100_000u32] {
        let mut word = Word::new(2, 2 * count);
        word.main.extend(b"a\r".repeat(count as usize + 1));
        word.pieces(1, 2 * count + 2);
        word.part(2, &places((0..count).map(|n| 2 * n).chain([2 * count + 2]), 2 * count as usize));
        word.part(3, &places((0..=count).map(|n| 2 * n), 0));
        let doc = word.read().unwrap();
        let named = doc.losses.contains(&Loss::Other("Notes and text boxes deep inside of others".into()));
        assert_eq!((doc.stories.len().min(4), named), (count.min(4) as usize, count > 4));
    }
}

#[test]
fn text_is_not_multiplied() {
    for (count, is_fine) in [(1, true), (2, true), (130, false)] {
        let mut word = Word::new(count as u32 * 100_000, 0);
        word.main.extend(b"a\r".repeat(50_000));
        word.pieces(count, 100_000);
        assert_eq!(word.read().map(|doc| doc.body.len()), if is_fine { Ok(count * 50_000) } else { Err(Error::Damaged) });
    }
}

#[test]
fn pages_of_formats_are_not_multiplied() {
    for (count, is_fine) in [(1, true), (100_000, false)] {
        let mut word = Word::new(2, 0);
        word.main.extend(b"a\r");
        word.pieces(1, 2);
        word.main.resize(4096, 0);
        let mut page = vec![0u8; 512];
        (0..=101).for_each(|n| put(&mut page, 4 * n, 2048 + n as u32));
        page[511] = 101;
        word.main.extend(page);
        let mut bytes = vec![0u8; 4 * (count + 1)];
        (0..count).for_each(|_| bytes.extend(8u32.to_le_bytes()));
        word.part(12, &bytes);
        assert_eq!(word.read().is_ok(), is_fine);
    }
}
