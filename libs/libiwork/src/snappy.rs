// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Unpacks the Snappy blocks of IWA parts. Each has a head of four bytes: 0 and its
//! packed size. There are no checksums.

use crate::Error;
use alloc::vec::Vec;

/// All blocks of a part. `most` is the largest size that is allowed.
pub fn unpack(mut packed: &[u8], most: usize) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    while let Some((head, rest)) = packed.split_first_chunk::<4>() {
        let size = usize::from(head[1]) | usize::from(head[2]) << 8 | usize::from(head[3]) << 16;
        let (block, rest) = rest.split_at_checked(size).ok_or(Error::Damaged)?;
        if head[0] != 0 {
            return Err(Error::Damaged);
        }
        unpack_block(block, &mut out, most)?;
        packed = rest;
    }
    if packed.is_empty() { Ok(out) } else { Err(Error::Damaged) }
}

fn unpack_block(block: &[u8], out: &mut Vec<u8>, most: usize) -> Result<(), Error> {
    let mut rest = block;
    let size = crate::proto::varint(&mut rest).ok_or(Error::Damaged)?;
    let start = out.len();
    let end = usize::try_from(size).ok().and_then(|size| start.checked_add(size)).filter(|end| *end <= most);
    let end = end.ok_or(Error::TooLarge)?;
    while let Some((tag, after)) = rest.split_first() {
        rest = after;
        let mut number = |bytes: usize| -> Option<usize> {
            let (number, after) = rest.split_at_checked(bytes)?;
            rest = after;
            Some(number.iter().rev().fold(0, |sum, byte| sum << 8 | usize::from(*byte)))
        };
        let high = usize::from(tag >> 2);
        let copy = match tag & 3 {
            0 => {
                let length = if high < 60 { Some(high) } else { number(high - 59) };
                let length = length.and_then(|length| length.checked_add(1)).ok_or(Error::Damaged)?;
                let (letters, after) = rest.split_at_checked(length).ok_or(Error::Damaged)?;
                if length > end - out.len() {
                    return Err(Error::Damaged);
                }
                out.extend_from_slice(letters);
                rest = after;
                continue;
            }
            1 => number(1).map(|low| ((high & 7) + 4, usize::from(tag >> 5) << 8 | low)),
            2 => number(2).map(|back| (high + 1, back)),
            _ => number(4).map(|back| (high + 1, back)),
        };
        let (length, back) = copy.ok_or(Error::Damaged)?;
        // A copy reaches back only within its own block, and may overlap itself.
        if back == 0 || back > out.len() - start || length > end - out.len() {
            return Err(Error::Damaged);
        }
        for _ in 0..length {
            out.push(out[out.len() - back]);
        }
    }
    if out.len() == end { Ok(()) } else { Err(Error::Damaged) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_copies() {
        // "abcd", then six letters from four back, then "x"
        let block = [11, 3 << 2, b'a', b'b', b'c', b'd', 2 | 5 << 2, 4, 0, 0, b'x'];
        let mut packed = alloc::vec![0, block.len() as u8, 0, 0];
        packed.extend(block);
        assert_eq!(unpack(&packed, 100).unwrap(), b"abcdabcdabx");
        assert_eq!(unpack(&packed, 10), Err(Error::TooLarge));
        for end in 1..packed.len() {
            assert!(unpack(&packed[..end], 100).is_err());
        }
        packed[4] = 12;
        assert_eq!(unpack(&packed, 100), Err(Error::Damaged));
    }

    #[test]
    fn copies_stay_in_their_block() {
        assert_eq!(unpack(&[0, 5, 0, 0, 4, 2 | 3 << 2, 1, 0, 0], 100), Err(Error::Damaged));
    }
}
