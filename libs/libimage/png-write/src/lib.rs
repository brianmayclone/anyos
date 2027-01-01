// SPDX-License-Identifier: MIT
#![no_std]
extern crate alloc;
use alloc::vec::Vec;

/// CRC-32 lookup table (IEEE 802.3 polynomial)
fn crc32_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0u32;
    while i < 256 {
        let mut crc = i;
        let mut j = 0;
        while j < 8 {
            if crc & 1 != 0 {
                crc = 0xEDB88320 ^ (crc >> 1);
            } else {
                crc >>= 1;
            }
            j += 1;
        }
        table[i as usize] = crc;
        i += 1;
    }
    table
}

fn crc32(table: &[u32; 256], data: &[u8]) -> u32 {
    let mut crc = 0xFFFFFFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

fn crc32_update(table: &[u32; 256], crc: u32, data: &[u8]) -> u32 {
    let mut c = crc;
    for &b in data {
        c = table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c
}

/// Encode ARGB pixel data as a PNG file (uncompressed deflate stored blocks).
pub fn encode_png(width: u32, height: u32, pixels: &[u32]) -> Option<Vec<u8>> {
    let crc_table = crc32_table();

    let row_bytes = (width as usize).checked_mul(3)?.checked_add(1)?;
    let total_raw = (height as usize).checked_mul(row_bytes)?;
    if width == 0 || height == 0 || pixels.len() != width as usize * height as usize {
        return None;
    }
    let blocks = total_raw.div_ceil(65535);
    let idat_data_size = total_raw
        .checked_add(blocks.checked_mul(5)?)?
        .checked_add(6)?;
    if idat_data_size > i32::MAX as usize {
        return None;
    }
    let mut out = Vec::new();
    out.try_reserve_exact(idat_data_size + 57).ok()?;

    // PNG Signature
    out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    // IHDR chunk
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 2; // color type: RGB
    write_chunk(&mut out, &crc_table, b"IHDR", &ihdr);

    // IDAT chunk — build data inline
    out.extend_from_slice(&(idat_data_size as u32).to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(b"IDAT");

    // Zlib header (deflate, no dict, compression level 1)
    out.push(0x78);
    out.push(0x01);

    // A stored block may end in the middle of an RGB triple. Consume a
    // continuous byte stream, preserving the remaining channels and row filter.
    let mut bytes = pixels.chunks_exact(width as usize).flat_map(|row| {
        core::iter::once(0u8).chain(row.iter().flat_map(|&p| {
            let [_, r, g, b] = p.to_be_bytes();
            [r, g, b]
        }))
    });
    let (mut adler_a, mut adler_b) = (1u32, 0u32);
    let mut remaining = total_raw;
    while remaining > 0 {
        let n = remaining.min(65535);
        remaining -= n;
        out.push((remaining == 0) as u8);
        out.extend_from_slice(&(n as u16).to_le_bytes());
        out.extend_from_slice(&(!(n as u16)).to_le_bytes());
        for byte in bytes.by_ref().take(n) {
            out.push(byte);
            adler_a = (adler_a + byte as u32) % 65521;
            adler_b = (adler_b + adler_a) % 65521;
        }
    }

    // Adler-32 checksum (big-endian)
    let adler = (adler_b << 16) | adler_a;
    out.extend_from_slice(&adler.to_be_bytes());

    // IDAT CRC (over "IDAT" + all data bytes)
    let crc = crc32(&crc_table, &out[crc_start..]);
    out.extend_from_slice(&crc.to_be_bytes());

    // IEND chunk
    write_chunk(&mut out, &crc_table, b"IEND", &[]);

    Some(out)
}

fn write_chunk(out: &mut Vec<u8>, crc_table: &[u32; 256], chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    // CRC over type + data
    let mut crc = 0xFFFFFFFFu32;
    crc = crc32_update(crc_table, crc, chunk_type);
    crc = crc32_update(crc_table, crc, data);
    out.extend_from_slice(&(!crc).to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_blocks_can_split_pixels() {
        let pixels: Vec<_> = (0..256 * 192).map(|p| p | 0xff000000).collect();
        let png = encode_png(256, 192, &pixels).unwrap();
        let mut offset = 43; // Signature, IHDR, IDAT header, zlib header.
        let mut raw = Vec::new();
        loop {
            let last = png[offset];
            let n = u16::from_le_bytes([png[offset + 1], png[offset + 2]]);
            assert_eq!(png[offset + 3..offset + 5], (!n).to_le_bytes());
            offset += 5;
            raw.extend_from_slice(&png[offset..offset + n as usize]);
            offset += n as usize;
            if last == 1 {
                break;
            }
        }
        assert_eq!(raw.len(), 769 * 192);
        for (y, row) in raw.chunks_exact(769).enumerate() {
            assert_eq!(row[0], 0);
            for (x, rgb) in row[1..].chunks_exact(3).enumerate() {
                assert_eq!(rgb, [0, y as u8, x as u8]);
            }
        }
    }

    #[test]
    fn invalid_dimensions_are_rejected() {
        assert!(encode_png(0, 0, &[]).is_none());
        assert!(encode_png(2, 2, &[1, 2]).is_none());
        assert!(encode_png(u32::MAX, u32::MAX, &[]).is_none());
    }
}
