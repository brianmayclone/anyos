// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT

//! WebP image decoder for still VP8, VP8L and VP8X with alpha.
//!
//! Supports:
//!   - VP8L bitstream (lossless WebP)
//!   - SUBTRACT_GREEN transform
//!   - PREDICTOR_TRANSFORM (all 14 predictor modes)
//!   - COLOR_INDEXING_TRANSFORM (palette images)
//!   - COLOR_TRANSFORM
//!   - LZ77 backward references
//!   - Color cache
//!   - Single and multi-group Huffman meta-images
//!
//! Animated containers are unsupported. ICC and EXIF metadata are skipped.
//!
//! Reference: <https://developers.google.com/speed/webp/docs/webp_lossless_bitstream_specification>

#[path = "webp/codec/mod.rs"]
mod codec;

use crate::types::*;
use alloc::vec;

// ── RIFF / WebP container ─────────────────────────────────────────────────

// A still frame can require several work planes in addition to the
// caller's ARGB buffer. Bound allocation already at image probe time.
fn supported_dimensions(w: u32, h: u32) -> bool {
    w > 0 && h > 0 && w <= 16384 && h <= 16384 && u64::from(w) * u64::from(h) <= 16 * 1024 * 1024
}

pub fn probe(data: &[u8]) -> Option<ImageInfo> {
    if data.len() < 12 {
        return None;
    }
    if &data[0..4] != b"RIFF" || &data[8..12] != b"WEBP" {
        return None;
    }
    let (w, h) = container_dimensions(data)?;
    if !supported_dimensions(w, h) {
        return None;
    }
    Some(ImageInfo {
        width: w,
        height: h,
        format: FMT_WEBP,
        scratch_needed: 0,
    })
}

pub fn decode(data: &[u8], out: &mut [u32], _scratch: &mut [u8]) -> i32 {
    if data.len() < 12 {
        return ERR_INVALID_DATA;
    }
    if &data[0..4] != b"RIFF" || &data[8..12] != b"WEBP" {
        return ERR_INVALID_DATA;
    }
    let (width, height) = match container_dimensions(data) {
        Some(dims) => dims,
        None => return ERR_INVALID_DATA,
    };

    let count = width as u64 * height as u64;
    if !supported_dimensions(width, height) {
        return ERR_UNSUPPORTED;
    }
    if count > out.len() as u64 {
        return ERR_BUFFER_TOO_SMALL;
    }
    let out = &mut out[..count as usize];
    let declared = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    let Some(data) = data.get(..declared.saturating_add(8)) else {
        return ERR_INVALID_DATA;
    };
    // Walk RIFF chunks — collect VP8/VP8L/VP8X/ALPH
    let mut pos = 12usize;
    let mut vp8_chunk: Option<&[u8]> = None;
    let mut vp8l_chunk: Option<&[u8]> = None;
    let mut alph_chunk: Option<&[u8]> = None;
    let mut is_animated = false;

    while pos + 8 <= data.len() {
        let tag = &data[pos..pos + 4];
        let size = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]])
            as usize;
        pos += 8;
        let Some(chunk) = data.get(pos..pos.saturating_add(size)) else {
            return ERR_INVALID_DATA;
        };

        match tag {
            b"VP8L" => {
                if vp8l_chunk.replace(chunk).is_some() {
                    return ERR_INVALID_DATA;
                }
            }
            b"VP8 " => {
                if vp8_chunk.replace(chunk).is_some() {
                    return ERR_INVALID_DATA;
                }
            }
            b"VP8X" if size != 10 || pos != 20 => return ERR_INVALID_DATA,
            b"VP8X" if chunk[0] & 2 != 0 => return ERR_UNSUPPORTED,
            b"ALPH" => {
                if alph_chunk.replace(chunk).is_some() {
                    return ERR_INVALID_DATA;
                }
            }
            b"ANIM" | b"ANMF" => {
                is_animated = true;
            }
            _ => {}
        }

        pos = pos.saturating_add(size.saturating_add(1) & !1); // RIFF pads chunks to even size
    }

    if pos != data.len() {
        return ERR_INVALID_DATA;
    }
    if is_animated {
        return ERR_UNSUPPORTED;
    }

    match (vp8l_chunk, vp8_chunk) {
        (Some(chunk), None) if alph_chunk.is_none() => {
            if chunk.len() < 5 {
                return ERR_INVALID_DATA;
            }
            let bits = u32::from_le_bytes(chunk[1..5].try_into().unwrap());
            if width != (bits & 0x3fff) + 1 || height != ((bits >> 14) & 0x3fff) + 1 {
                return ERR_INVALID_DATA;
            }
            codec::decode_lossless(chunk, width, height, false, out)
        }
        (None, Some(chunk)) => {
            let rc = codec::decode(chunk, width, height, out);
            if rc != ERR_OK {
                return rc;
            }
            if let Some(alpha) = alph_chunk {
                return apply_alpha_chunk(alpha, out, width as usize, height as usize);
            }
            ERR_OK
        }
        _ => ERR_INVALID_DATA,
    }
}

/// Extract dimensions from the RIFF container without full decode.
fn container_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    let mut pos = 12usize;
    while pos + 8 <= data.len() {
        let tag = &data[pos..pos + 4];
        let size = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]])
            as usize;
        pos += 8;

        if tag == b"VP8L" && pos < data.len() && data[pos] == 0x2F {
            if pos + 4 >= data.len() {
                return None;
            }
            let v = (data[pos + 1] as u32)
                | ((data[pos + 2] as u32) << 8)
                | ((data[pos + 3] as u32) << 16)
                | ((data[pos + 4] as u32) << 24);
            let w = (v & 0x3FFF) + 1;
            let h = ((v >> 14) & 0x3FFF) + 1;
            return Some((w, h));
        }

        if tag == b"VP8 " && size >= 10 {
            // VP8 lossy: 3 bytes frame tag, then starts at byte 3
            // Keyframe: bytes 3..5 = 0x9D012A, then 2 bytes width LE, 2 bytes height LE
            let d = &data[pos..];
            if d.len() >= 10 && d[3] == 0x9D && d[4] == 0x01 && d[5] == 0x2A {
                let w = u16::from_le_bytes([d[6], d[7]]) as u32 & 0x3FFF;
                let h = u16::from_le_bytes([d[8], d[9]]) as u32 & 0x3FFF;
                return Some((w, h));
            }
        }

        if tag == b"VP8X" && pos + 10 <= data.len() {
            let w = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], 0]) + 1;
            let h = u32::from_le_bytes([data[pos + 7], data[pos + 8], data[pos + 9], 0]) + 1;
            return Some((w, h));
        }

        pos = pos.saturating_add(size.saturating_add(1) & !1);
    }
    None
}

// VP8X alpha payload. Reconstruct the filter in raster order after
// decompressing the headerless VP8L green plane, if present.
fn apply_alpha_chunk(data: &[u8], pixels: &mut [u32], width: usize, height: usize) -> i32 {
    let Some((&header, payload)) = data.split_first() else {
        return ERR_INVALID_DATA;
    };
    let count = width * height;
    if header >> 6 != 0 || ((header >> 4) & 3) > 1 {
        return ERR_INVALID_DATA;
    }
    match header & 3 {
        0 => {
            if payload.len() != count {
                return ERR_INVALID_DATA;
            }
            for (p, &a) in pixels.iter_mut().zip(payload) {
                *p = (*p & 0x00ff_ffff) | (a as u32) << 24;
            }
        }
        1 => {
            let mut plane = vec![0u32; count];
            let rc = codec::decode_lossless(payload, width as u32, height as u32, true, &mut plane);
            if rc != ERR_OK {
                return rc;
            }
            for (p, sample) in pixels.iter_mut().zip(plane) {
                *p = (*p & 0x00ff_ffff) | ((sample & 0xff00) << 16);
            }
        }
        _ => return ERR_UNSUPPORTED,
    }
    let filter = (header >> 2) & 3;
    if filter == 0 {
        return ERR_OK;
    }
    for i in 1..count {
        let left = if i % width == 0 { i - width } else { i - 1 };
        let above = if i < width { left } else { i - width };
        let predictor = match filter {
            1 => pixels[left] >> 24,
            2 => pixels[above] >> 24,
            _ if i < width || i % width == 0 => pixels[left] >> 24,
            _ => {
                let a = (pixels[left] >> 24) as i32;
                let b = (pixels[above] >> 24) as i32;
                let c = (pixels[above - 1] >> 24) as i32;
                (a + b - c).clamp(0, 255) as u32
            }
        };
        pixels[i] = pixels[i].wrapping_add(predictor << 24);
    }
    ERR_OK
}
