// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! The natural size of a picture. OpenDocument cuts pictures by lengths of it.

use libdocument::length::INCH;
use libdocument::Length;

fn n16(bytes: &[u8], at: usize) -> Option<i64> {
    Some(i64::from(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?)))
}

fn n32(bytes: &[u8], at: usize) -> Option<i64> {
    Some(i64::from(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?)))
}

/// Width and height of a PNG or JPEG file.
pub fn size(bytes: &[u8]) -> Option<[Length; 2]> {
    let (dots, per_inch) = if bytes.starts_with(b"\x89PNG") { png(bytes)? } else { jpeg(bytes)? };
    let length = |n: usize| (dots[n] * INCH / per_inch[n].max(1)).clamp(1, 1 << 40);
    (dots[0] > 0 && dots[1] > 0).then(|| [length(0), length(1)])
}

const USUAL: [i64; 2] = [96, 96];

fn png(bytes: &[u8]) -> Option<([i64; 2], [i64; 2])> {
    let dots = [n32(bytes, 16)?, n32(bytes, 20)?];
    let mut at = 8usize;
    // The dots per metre stand before the picture itself.
    while let (Some(size), Some(kind)) = (n32(bytes, at), bytes.get(at + 4..at + 8)) {
        match kind {
            b"pHYs" if bytes.get(at + 16) == Some(&1) => {
                let inch = |at| Some((n32(bytes, at)? * 254 + 5000) / 10_000);
                return Some((dots, [inch(at + 8)?, inch(at + 12)?]));
            }
            b"IDAT" => break,
            _ => at = at.checked_add(size as usize)?.checked_add(12)?,
        }
    }
    Some((dots, USUAL))
}

fn jpeg(bytes: &[u8]) -> Option<([i64; 2], [i64; 2])> {
    if !bytes.starts_with(b"\xFF\xD8") {
        return None;
    }
    let (mut at, mut inch) = (2usize, USUAL);
    loop {
        let (sign, kind) = (*bytes.get(at)?, *bytes.get(at + 1)?);
        if sign != 0xFF {
            return None;
        }
        let size = n16(bytes, at + 2)?;
        match kind {
            0xE0 if bytes.get(at + 4..at + 8) == Some(b"JFIF") => {
                let dots = [n16(bytes, at + 12)?, n16(bytes, at + 14)?];
                match bytes.get(at + 11)? {
                    1 if dots[0] > 0 => inch = dots,
                    2 if dots[0] > 0 => inch = dots.map(|n| (n * 254 + 50) / 100),
                    _ => {}
                }
            }
            0xC0..=0xCF if !matches!(kind, 0xC4 | 0xC8 | 0xCC) => return Some(([n16(bytes, at + 7)?, n16(bytes, at + 5)?], inch)),
            _ => {}
        }
        at = at.checked_add(2 + size.max(2) as usize)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_found() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0DIHDR\0\0\0\x60\0\0\0\x30\x08\x02\0\0\0\0\0\0\0".to_vec();
        assert_eq!(size(&png), Some([INCH, INCH / 2]));
        png.extend(b"\0\0\0\x09pHYs\0\0\x0E\xC4\0\0\x1D\x87\x01\0\0\0\0");
        assert_eq!(size(&png), Some([INCH, INCH / 4]));
        let jpeg = b"\xFF\xD8\xFF\xE0\0\x10JFIF\0\x01\x01\x01\0\x48\0\x48\0\0\xFF\xC0\0\x11\x08\0\x48\0\x90\x03\0\0\0";
        assert_eq!(size(jpeg), Some([2 * INCH, INCH]));
        for end in 0..jpeg.len() {
            let _ = (size(&jpeg[..end]), size(&png[..end]));
        }
    }
}
