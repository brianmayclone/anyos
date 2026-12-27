// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! PNG decoder for all colour types and depths, also interlaced.

#[path = "png/filter.rs"] // also for tests/graphics/png_gray.rs
mod filter;

use crate::types::*;
use crate::deflate;

const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

fn read_u32_be(data: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

/// Color types we support.
const CT_GRAY: u8 = 0;
const CT_RGB: u8 = 2;
const CT_PALETTE: u8 = 3;
const CT_GRAY_ALPHA: u8 = 4;
const CT_RGBA: u8 = 6;

/// Samples per pixel, `None` for a combination that PNG does not have.
fn samples(color_type: u8, bit_depth: u8) -> Option<usize> {
    match (color_type, bit_depth) {
        (CT_GRAY, 1 | 2 | 4 | 8 | 16) | (CT_PALETTE, 1 | 2 | 4 | 8) => Some(1),
        (CT_GRAY_ALPHA, 8 | 16) => Some(2),
        (CT_RGB, 8 | 16) => Some(3),
        (CT_RGBA, 8 | 16) => Some(4),
        _ => None,
    }
}

fn raw_row_bytes(width: usize, bit_depth: u8, color_type: u8) -> Option<usize> {
    Some(width.checked_mul(samples(color_type, bit_depth)? * bit_depth as usize)?.div_ceil(8))
}

/// First column and row, and the distance to the next ones, of the seven
/// smaller pictures of an interlaced file.
const PASSES: [(usize, usize, usize, usize); 7] =
    [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)];

fn pass_size(width: usize, height: usize, (x, y, dx, dy): (usize, usize, usize, usize)) -> (usize, usize) {
    (width.saturating_sub(x).div_ceil(dx), height.saturating_sub(y).div_ceil(dy))
}

/// Bytes of all rows with their filter bytes. `method` is the last byte of IHDR.
fn filtered_size(width: usize, height: usize, bit_depth: u8, color_type: u8, method: u8) -> Option<usize> {
    match method {
        0 => (raw_row_bytes(width, bit_depth, color_type)? + 1).checked_mul(height),
        1 => {
            let mut total = 0usize;
            for pass in PASSES {
                let (w, h) = pass_size(width, height, pass);
                if w > 0 {
                    total = total.checked_add((raw_row_bytes(w, bit_depth, color_type)? + 1).checked_mul(h)?)?;
                }
            }
            Some(total)
        }
        _ => None,
    }
}

/// Probe a PNG file.
pub fn probe(data: &[u8]) -> Option<ImageInfo> {
    if data.len() < 33 || data[0..8] != PNG_SIG {
        return None;
    }

    // IHDR must be first chunk
    let chunk_len = read_u32_be(data, 8) as usize;
    if &data[12..16] != b"IHDR" || chunk_len != 13 {
        return None;
    }

    let width = read_u32_be(data, 16);
    let height = read_u32_be(data, 20);
    let bit_depth = data[24];
    let color_type = data[25];

    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return None;
    }
    // Count total IDAT compressed data size (decode needs this in scratch)
    let mut idat_total = 0usize;
    let mut cpos = 8usize;
    while cpos + 12 <= data.len() {
        let clen = read_u32_be(data, cpos) as usize;
        if &data[cpos + 4..cpos + 8] == b"IDAT" {
            idat_total = idat_total.saturating_add(clen);
        }
        cpos = cpos.saturating_add(12).saturating_add(clen);
    }

    // Scratch: decompressed scanlines + IDAT compressed data
    let decompressed_size = filtered_size(width as usize, height as usize, bit_depth, color_type, data[28])?;
    // A damaged length does not ask for more than the file has.
    let scratch = decompressed_size.checked_add(idat_total.min(data.len()).max(1024))?;

    Some(ImageInfo {
        width,
        height,
        format: FMT_PNG,
        scratch_needed: u32::try_from(scratch).ok()?,
    })
}

/// The chunks of a file. A damaged length ends the list with an error.
fn chunks(data: &[u8]) -> impl Iterator<Item = Result<(&[u8], &[u8]), i32>> + '_ {
    let mut rest = data.get(8..).unwrap_or(&[]);
    core::iter::from_fn(move || {
        // Length, type, data and checksum.
        if rest.len() < 12 {
            return None;
        }
        let length = read_u32_be(rest, 0) as usize;
        let Some(contents) = rest[8..].get(..length).filter(|_| rest.len() - 12 >= length) else {
            rest = &[];
            return Some(Err(ERR_INVALID_DATA));
        };
        let kind = &rest[4..8];
        rest = &rest[12 + length..];
        Some(Ok((kind, contents)))
    })
}

/// Colours of a file that are not in the pixels themselves.
struct Colors {
    /// Colours by index, or by value for grey with up to 8 bits.
    table: [u32; 256],
    known: usize,
    /// The one RGB or 16 bit grey value that is transparent, as in the file.
    clear: Option<[u8; 6]>,
}

/// Decode PNG data into ARGB8888 pixels.
pub fn decode(data: &[u8], out: &mut [u32], scratch: &mut [u8]) -> i32 {
    if data.len() < 33 || data[0..8] != PNG_SIG {
        return ERR_INVALID_DATA;
    }

    // Parse IHDR
    let width = read_u32_be(data, 16) as usize;
    let height = read_u32_be(data, 20) as usize;
    let (bit_depth, color_type) = (data[24], data[25]);
    if width == 0 || height == 0 {
        return ERR_INVALID_DATA;
    }
    if out.len() < width * height {
        return ERR_BUFFER_TOO_SMALL;
    }

    let mut colors = Colors { table: [0xFF000000; 256], known: 256, clear: None };
    if color_type == CT_PALETTE {
        colors.known = 0;
    } else if bit_depth <= 8 {
        let most = (1u32 << bit_depth) - 1;
        for value in 0..=most {
            colors.table[value as usize] |= value * 255 / most * 0x010101;
        }
    }
    let (mut packed, mut packed_chunks, mut only) = (0usize, 0, &[][..]);
    for chunk in chunks(data) {
        let (kind, chunk) = match chunk {
            Ok(chunk) => chunk,
            Err(code) => return code,
        };
        match kind {
            b"IDAT" => {
                (packed, only) = (packed + chunk.len(), chunk);
                packed_chunks += 1;
            }
            b"PLTE" if color_type == CT_PALETTE => {
                colors.known = (chunk.len() / 3).min(256);
                for (color, rgb) in colors.table.iter_mut().zip(chunk.chunks_exact(3)) {
                    *color = u32::from_be_bytes([255, rgb[0], rgb[1], rgb[2]]);
                }
            }
            b"tRNS" => match (color_type, chunk) {
                (CT_PALETTE, _) => {
                    for (color, &alpha) in colors.table[..colors.known].iter_mut().zip(chunk) {
                        *color = *color & 0x00FF_FFFF | (alpha as u32) << 24;
                    }
                }
                (CT_GRAY, &[high, low, ..]) if bit_depth == 16 => colors.clear = Some([high, low, high, low, high, low]),
                (CT_GRAY, &[_, value, ..]) => colors.table[value as usize] &= 0x00FF_FFFF,
                (CT_RGB, _) => colors.clear = chunk.first_chunk().copied(),
                _ => {}
            },
            _ => {}
        }
    }
    if packed == 0 {
        return ERR_INVALID_DATA;
    }
    if colors.known == 0 {
        return ERR_UNSUPPORTED;
    }

    let Some(size) = filtered_size(width, height, bit_depth, color_type, data[28]) else {
        return ERR_UNSUPPORTED;
    };
    let Some((rows, joined)) = scratch.split_at_mut_checked(size) else {
        return ERR_SCRATCH_TOO_SMALL;
    };
    // The data can be spread over many chunks.
    let packed = if packed_chunks == 1 {
        only
    } else {
        let mut end = 0;
        for (_, chunk) in chunks(data).flatten().filter(|(kind, _)| *kind == b"IDAT") {
            let Some(to) = joined.get_mut(end..end + chunk.len()) else {
                return ERR_SCRATCH_TOO_SMALL;
            };
            to.copy_from_slice(chunk);
            end += chunk.len();
        }
        &joined[..end]
    };

    // Two bytes of zlib and at least a checksum
    if packed.len() < 6 {
        return ERR_INVALID_DATA;
    }
    if packed[0] & 0x0F != 8 {
        return ERR_UNSUPPORTED; // Not deflate
    }
    if deflate::decompress(&packed[2..], rows) != size as i32 {
        return ERR_INVALID_DATA;
    }

    if data[28] == 0 {
        return pictures(rows, (width, height), bit_depth, color_type, &colors, |y, x, color| out[y * width + x] = color)
            .err().unwrap_or(ERR_OK);
    }
    let mut rows = rows;
    for pass in PASSES {
        let (w, h) = pass_size(width, height, pass);
        if w == 0 || h == 0 {
            continue;
        }
        let Some(row_bytes) = raw_row_bytes(w, bit_depth, color_type) else {
            return ERR_UNSUPPORTED;
        };
        let (own, rest) = rows.split_at_mut((row_bytes + 1) * h);
        rows = rest;
        let put = |y: usize, x: usize, color| out[(pass.1 + y * pass.3) * width + pass.0 + x * pass.2] = color;
        if let Err(code) = pictures(own, (w, h), bit_depth, color_type, &colors, put) {
            return code;
        }
    }
    ERR_OK
}

/// Undo the filters of a picture and hand over the colour of each pixel.
#[inline(always)]
fn pictures(
    rows: &mut [u8], (width, height): (usize, usize), bit_depth: u8, color_type: u8, colors: &Colors,
    mut put: impl FnMut(usize, usize, u32),
) -> Result<(), i32> {
    let samples = samples(color_type, bit_depth).ok_or(ERR_UNSUPPORTED)?;
    let size = raw_row_bytes(width, bit_depth, color_type).ok_or(ERR_UNSUPPORTED)? + 1;
    let step = (samples * bit_depth as usize).div_ceil(8);
    let argb = |a: u8, r: u8, g: u8, b: u8| u32::from_be_bytes([a, r, g, b]);
    let first = [0; 1];
    for y in 0..height {
        let (before, row) = rows.split_at_mut(y * size);
        let above = if y > 0 { &before[(y - 1) * size + 1..] } else { &first[1..] };
        let (kind, row) = row[..size].split_first_mut().ok_or(ERR_INVALID_DATA)?;
        if !filter::undo(*kind, step, above, row) {
            return Err(ERR_INVALID_DATA);
        }
        let row = &row[..];
        match (color_type, bit_depth) {
            (CT_GRAY | CT_PALETTE, 1 | 2 | 4 | 8) => {
                let bits = bit_depth as usize;
                for x in 0..width {
                    let index = if bits == 8 { row[x] as usize } else {
                        row[x * bits / 8] as usize >> (8 - bits - x * bits % 8) & ((1 << bits) - 1)
                    };
                    if index >= colors.known {
                        return Err(ERR_INVALID_DATA);
                    }
                    put(y, x, colors.table[index]);
                }
            }
            (CT_GRAY_ALPHA, 8) => row.chunks_exact(2).enumerate().for_each(|(x, p)| put(y, x, argb(p[1], p[0], p[0], p[0]))),
            (CT_RGB, 8) => {
                for (x, p) in row.chunks_exact(3).enumerate() {
                    put(y, x, argb(255, p[0], p[1], p[2]));
                }
                if let Some([_, r, _, g, _, b]) = colors.clear {
                    for (x, p) in row.chunks_exact(3).enumerate().filter(|(_, p)| **p == [r, g, b]) {
                        put(y, x, argb(0, p[0], p[1], p[2]));
                    }
                }
            }
            (CT_RGBA, 8) => row.chunks_exact(4).enumerate().for_each(|(x, p)| put(y, x, argb(p[3], p[0], p[1], p[2]))),
            // The upper halves of 16 bit samples are precise enough.
            _ => {
                for (x, p) in row.chunks_exact(samples * 2).enumerate() {
                    let sample = |i: usize| p[i * 2];
                    let alpha = match (samples, colors.clear) {
                        (2 | 4, _) => sample(samples - 1),
                        (_, Some(clear)) if clear[..p.len()] == *p => 0,
                        _ => 255,
                    };
                    put(y, x, if samples < 3 { argb(alpha, sample(0), sample(0), sample(0)) } else {
                        argb(alpha, sample(0), sample(1), sample(2))
                    });
                }
            }
        }
    }
    Ok(())
}
