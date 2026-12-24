//! The environment block of a new process and the vectors of the CRT.
use alloc::{string::String, vec::Vec};

/// Room set aside for the block in both address layouts. Windows limits
/// single variables only, this holds several blocks of 32767 characters.
pub(super) const LIMIT: usize = 0xb_0000;

/// Laid out for `base`: both pointer vectors, the UTF-16 block, the UTF-8
/// block. Each block ends with an empty string.
pub(super) struct Block {
    pub bytes: Vec<u8>,
    pub narrow: u64,
    pub wide: u64,
    pub envp: u64,
    pub wenvp: u64,
}

impl Block {
    /// `word` is the size of a pointer of the program.
    pub(super) fn new(base: u64, entries: &[String], word: usize) -> Option<Self> {
        let vector = (entries.len() + 1) * word;
        let mut bytes = alloc::vec![0; vector * 2];
        let wide = base + bytes.len() as u64;
        for (i, entry) in entries.iter().enumerate() {
            let at = base + bytes.len() as u64;
            bytes[vector + i * word..][..word].copy_from_slice(&at.to_le_bytes()[..word]);
            bytes.extend(entry.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        bytes.extend([0; 4]);
        let narrow = base + bytes.len() as u64;
        for (i, entry) in entries.iter().enumerate() {
            let at = base + bytes.len() as u64;
            bytes[i * word..][..word].copy_from_slice(&at.to_le_bytes()[..word]);
            bytes.extend_from_slice(entry.as_bytes());
            bytes.push(0);
        }
        bytes.extend([0; 2]);
        (bytes.len() <= LIMIT).then_some(Self { bytes, narrow, wide, envp: base, wenvp: base + vector as u64 })
    }
}
