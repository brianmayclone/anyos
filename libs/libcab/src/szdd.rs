// SPDX-License-Identifier: MIT
//! Single files packed by COMPRESS.EXE, `SZDD` at the start: LZSS with a window of 4 KiB.
//! Vendors pack drivers as `name.sy_` in this way or as a cabinet.
use alloc::vec::Vec;

const HEAD: usize = 14;
const WINDOW: usize = 4096;

/// Size of the unpacked file, from the first 14 bytes
pub fn size(b: &[u8]) -> Option<usize> {
    // The last byte of the mark is the only method there is. The next one is the letter
    // missing in the name.
    if b.get(..9)? != b"SZDD\x88\xf0\x27\x33A" {
        return None;
    }
    super::u32_at(b, 10)
}
/// The unpacked file. `None` for another format, a damaged file and one above `limit`.
pub fn open(b: &[u8], limit: usize) -> Option<Vec<u8>> {
    let size = size(b)?;
    if size > limit {
        return None;
    }
    let mut out: Vec<u8> = Vec::new();
    out.try_reserve_exact(size).ok()?;
    let mut input = b[HEAD..].iter().copied();
    while out.len() < size {
        let flags = input.next()?;
        for bit in 0..8 {
            if out.len() == size {
                break;
            }
            let first = input.next()?;
            if flags & 1 << bit != 0 {
                out.push(first);
                continue;
            }
            let second = input.next()?;
            // Places in the window, which starts being filled 16 bytes before its end
            let from = usize::from(first) | usize::from(second & 0xf0) << 4;
            let back = (out.len() + WINDOW - 16).wrapping_sub(from + 1) % WINDOW + 1;
            for _ in 0..(usize::from(second & 15) + 3).min(size - out.len()) {
                // In front of the file the window holds blanks.
                out.push(out.len().checked_sub(back).map_or(b' ', |at| out[at]));
            }
        }
    }
    Some(out)
}
