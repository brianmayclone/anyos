// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The streams of the file, where the text stands in them, and its formatting.

use crate::bytes::{need, places, u16_at, u32_at, western, Places};
use crate::Error;
use alloc::{vec, vec::Vec};
use core::ops::Range;
use libole::Container;

/// Tables of the file by their number in the header
pub mod part {
    pub const STYLES: usize = 1;
    pub const FOOTNOTE_REFS: usize = 2;
    pub const FOOTNOTES: usize = 3;
    pub const COMMENT_REFS: usize = 4;
    pub const COMMENTS: usize = 5;
    pub const SECTIONS: usize = 6;
    pub const HEADERS: usize = 11;
    pub const LETTERS: usize = 12;
    pub const PARAGRAPHS: usize = 13;
    pub const FONTS: usize = 15;
    pub const BOOKMARK_NAMES: usize = 21;
    pub const BOOKMARK_STARTS: usize = 22;
    pub const BOOKMARK_ENDS: usize = 23;
    pub const SETTINGS: usize = 31;
    pub const PIECES: usize = 33;
    pub const AUTHORS: usize = 36;
    pub const SHAPES: usize = 40;
    pub const ENDNOTE_REFS: usize = 46;
    pub const ENDNOTES: usize = 47;
    pub const HEADER_SHAPES: usize = 41;
    pub const BOXES: usize = 56;
    pub const HEADER_BOXES: usize = 58;
    pub const DRAWINGS: usize = 50;
    pub const LISTS: usize = 73;
    pub const LIST_USES: usize = 74;
}

/// Letters that stand together in the file
struct Piece {
    /// Numbers of letters in the text
    text: Range<u32>,
    /// Place of the first one in the main stream
    at: u32,
    /// Bytes per letter
    size: u32,
    /// Changes that hold for the whole piece
    changes: Range<usize>,
}

/// Bytes of the main stream with the same formatting
struct Run {
    bytes: Range<u32>,
    changes: Range<usize>,
}

pub struct File {
    pub main: Vec<u8>,
    pub table: Vec<u8>,
    pub data: Vec<u8>,
    /// The letters of all parts of the text, one after the other
    pub text: Vec<u16>,
    /// Sizes of the parts: text, footnotes, headers, macros, comments, endnotes, text boxes
    pub sizes: [u32; 8],
    first_table: usize,
    tables: usize,
    pieces: Vec<Piece>,
    letters: Vec<Run>,
    paragraphs: Vec<Run>,
    /// Changes of pieces that do not stand in the table as a list
    extra: Vec<u8>,
}

/// Bytes of text beyond twice the stream. Pieces may name the same bytes again, but
/// then a small file would become a huge text.
const SPARE_BYTES: usize = 1 << 16;

impl File {
    pub fn open(container: &Container) -> Result<File, Error> {
        if !container.has("WordDocument") {
            return Err(Error::NotADocument);
        }
        let main = container.read("WordDocument")?;
        if u16_at(&main, 0) != Some(0xA5EC) {
            // Word 2 and before had another sign.
            return Err(if matches!(u16_at(&main, 0), Some(0xA5DC | 0xA59B)) { Error::TooOld } else { Error::NotADocument });
        }
        let (version, flags) = (need(u16_at(&main, 2))?, need(u16_at(&main, 10))?);
        if version < 0xC1 {
            return Err(Error::TooOld);
        }
        if flags & 0x0100 != 0 {
            return Err(Error::Encrypted);
        }
        let table = container.read(if flags & 0x0200 != 0 { "1Table" } else { "0Table" })?;
        let data = if container.has("Data") { container.read("Data")? } else { Vec::new() };
        let words = usize::from(need(u16_at(&main, 32))?);
        let longs = 34 + 2 * words;
        let count = usize::from(need(u16_at(&main, longs))?);
        let sizes = core::array::from_fn(|n| u32_at(&main, longs + 2 + 4 * (n + 3)).filter(|_| n + 3 < count).unwrap_or(0));
        let first_table = longs + 2 + 4 * count + 2;
        let tables = usize::from(need(u16_at(&main, first_table - 2))?);
        let mut file = File {
            main, table, data, sizes, first_table, tables,
            text: Vec::new(), pieces: Vec::new(), letters: Vec::new(), paragraphs: Vec::new(), extra: Vec::new(),
        };
        file.read_pieces()?;
        file.letters = file.runs(part::LETTERS, false)?;
        file.paragraphs = file.runs(part::PARAGRAPHS, true)?;
        Ok(file)
    }

    /// Where a table stands in the table stream.
    pub fn place(&self, number: usize) -> Range<usize> {
        let at = self.first_table + 8 * number;
        let place = (number < self.tables).then(|| Some((u32_at(&self.main, at)? as usize, u32_at(&self.main, at + 4)? as usize))).flatten();
        let (start, size) = place.unwrap_or((0, 0));
        let start = start.min(self.table.len());
        start..start.saturating_add(size).min(self.table.len())
    }

    pub fn part(&self, number: usize) -> &[u8] {
        &self.table[self.place(number)]
    }

    pub fn places(&self, number: usize, size: usize) -> Places<'_> {
        places(self.part(number), size)
    }

    fn read_pieces(&mut self) -> Result<(), Error> {
        let whole = self.place(part::PIECES);
        let base = whole.start;
        let mut at = whole.start;
        let mut lists: Vec<Range<usize>> = Vec::new();
        while self.table.get(at) == Some(&1) && at < whole.end {
            let size = usize::from(need(u16_at(&self.table, at + 1))?);
            lists.push(at + 3..(at + 3 + size).min(whole.end));
            at += 3 + size;
        }
        if self.table.get(at) != Some(&2) || base == whole.end {
            return Err(Error::Damaged);
        }
        let table = core::mem::take(&mut self.table);
        let mut left = 2 * self.main.len() + SPARE_BYTES;
        let found = places(&table[(at + 5).min(whole.end)..whole.end], 8);
        for (number, piece) in found.data.iter().enumerate() {
            let text = found.at[number]..found.at[number + 1];
            let place = need(u32_at(piece, 2))?;
            let (at, size) = if place & 0x4000_0000 != 0 { ((place & 0x3FFF_FFFF) / 2, 1) } else { (place, 2) };
            if text.start != self.text.len() as u32 || text.end < text.start {
                return Err(Error::Damaged);
            }
            let bytes = (at as usize)..(at as usize).saturating_add((text.end - text.start) as usize * size as usize);
            let bytes = need(self.main.get(bytes))?;
            left = need(left.checked_sub(bytes.len()))?;
            if size == 1 {
                self.text.extend(bytes.iter().map(|b| western(*b)));
            } else {
                self.text.extend(bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])));
            }
            let short = need(u16_at(piece, 6))?;
            let changes = if short & 1 != 0 {
                lists.get(usize::from(short >> 1)).cloned().unwrap_or(0..0)
            } else {
                self.short_change(((short >> 1) & 0x7F) as u8, (short >> 8) as u8, table.len())
            };
            self.pieces.push(Piece { text, at, size, changes });
        }
        self.table = table;
        // Changes in the short form stand behind the table from now on.
        self.table.append(&mut self.extra);
        if self.text.is_empty() { Err(Error::Damaged) } else { Ok(()) }
    }

    /// A change in one word, as a list of one change.
    fn short_change(&mut self, code: u8, value: u8, table: usize) -> Range<usize> {
        let code: u16 = match code {
            0x05 => 0x2403,
            0x07 => 0x2405,
            0x08 => 0x2406,
            0x09 => 0x2407,
            0x41 => 0x0800,
            0x42 => 0x0801,
            0x55 => 0x0835,
            0x56 => 0x0836,
            0x57 => 0x0837,
            0x5A => 0x083A,
            0x5B => 0x083B,
            0x5C => 0x083C,
            0x5E => 0x2A3E,
            0x62 => 0x2A42,
            0x68 => 0x2A48,
            _ => return 0..0,
        };
        let start = table + self.extra.len();
        self.extra.extend(code.to_le_bytes());
        self.extra.push(value);
        start..start + 3
    }

    /// The runs in all pages of formatting. Their changes stand in the main stream.
    fn runs(&self, number: usize, paragraphs: bool) -> Result<Vec<Run>, Error> {
        let pages = self.places(number, 4);
        // Each page stands there once.
        if pages.data.len() > self.main.len() / 512 {
            return Err(Error::Damaged);
        }
        let mut runs: Vec<Run> = Vec::new();
        for page in pages.data {
            let start = (need(u32_at(page, 0))? & 0x3F_FFFF) as usize * 512;
            let bytes = need(self.main.get(start..start + 512))?;
            let count = usize::from(bytes[511]);
            for n in 0..count {
                let (from, to) = (need(u32_at(bytes, 4 * n))?, need(u32_at(bytes, 4 * n + 4))?);
                let entry = 4 * (count + 1) + n * if paragraphs { 13 } else { 1 };
                let at = usize::from(*need(bytes.get(entry))?) * 2;
                let changes = match (at, bytes[at.min(511)]) {
                    (0, _) => 0..0,
                    (_, 0) if paragraphs => at + 2..at + 2 + 2 * usize::from(*need(bytes.get(at + 1))?),
                    (_, size) if paragraphs => at + 1..at + 2 * usize::from(size),
                    (_, size) => at + 1..at + 1 + usize::from(size),
                };
                if changes.end > 511 || to < from {
                    return Err(Error::Damaged);
                }
                runs.push(Run { bytes: from..to, changes: start + changes.start..start + changes.end });
            }
        }
        runs.sort_by_key(|run| run.bytes.start);
        Ok(runs)
    }

    fn piece(&self, letter: u32) -> Option<&Piece> {
        self.pieces.get(self.pieces.partition_point(|piece| piece.text.end <= letter))
    }

    fn run<'a>(&self, runs: &'a [Run], piece: &Piece, letter: u32) -> Option<&'a Run> {
        let at = piece.at.checked_add((letter - piece.text.start).checked_mul(piece.size)?)?;
        let run = runs.get(runs.partition_point(|run| run.bytes.start <= at).checked_sub(1)?)?;
        (run.bytes.end > at).then_some(run)
    }

    /// Formatting of a letter, and the number of the first letter that has another.
    pub fn letter(&self, letter: u32) -> (Format<'_>, u32) {
        let Some(piece) = self.piece(letter) else { return (Format::default(), letter + 1) };
        let run = self.run(&self.letters, piece, letter);
        let at = piece.at + (letter - piece.text.start) * piece.size;
        let end = run.map_or(1, |run| (run.bytes.end - at).div_ceil(piece.size));
        let format = self.format(run, piece);
        (format, letter.saturating_add(end.max(1)).min(piece.text.end))
    }

    /// Formatting of the paragraph that ends with this letter.
    pub fn paragraph(&self, letter: u32) -> Format<'_> {
        let Some(piece) = self.piece(letter) else { return Format::default() };
        self.format(self.run(&self.paragraphs, piece, letter), piece)
    }

    fn format(&self, run: Option<&Run>, piece: &Piece) -> Format<'_> {
        let changes = run.map_or(0..0, |run| run.changes.clone());
        Format {
            key: (changes.start, piece.changes.start),
            own: self.main.get(changes).unwrap_or(&[]),
            piece: self.table.get(piece.changes.clone()).unwrap_or(&[]),
        }
    }

    pub fn units(&self, range: Range<u32>) -> &[u16] {
        let end = (range.end as usize).min(self.text.len());
        &self.text[(range.start as usize).min(end)..end]
    }

    /// The range of letters of a part of the text by its number in `sizes`.
    pub fn story(&self, number: usize) -> Range<u32> {
        let start = self.sizes[..number].iter().fold(0u32, |sum, size| sum.saturating_add(*size));
        start..start.saturating_add(self.sizes[number])
    }
}

#[derive(Clone, Copy, Default)]
pub struct Format<'a> {
    /// Tells apart formats that are not the same
    pub key: (usize, usize),
    pub own: &'a [u8],
    pub piece: &'a [u8],
}

/// Strings of a table with two bytes per letter
pub fn names(bytes: &[u8]) -> Vec<Vec<u16>> {
    if u16_at(bytes, 0) != Some(0xFFFF) {
        return vec![];
    }
    let (count, extra) = (u16_at(bytes, 2).unwrap_or(0), usize::from(u16_at(bytes, 4).unwrap_or(0)));
    let mut at = 6;
    let mut found = Vec::new();
    for _ in 0..count {
        let Some((name, end)) = crate::bytes::string(bytes, at) else { break };
        found.push(name);
        at = end + extra;
    }
    found
}
