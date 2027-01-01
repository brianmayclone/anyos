// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Reads the files of pictures that a document holds.

use alloc::vec;
use libdocument::Media;
use crate::Bitmap;

/// Larger ones are shown as an empty frame. The file keeps them.
const MOST_PIXELS: u64 = 40_000_000;

pub fn decode(media: &Media) -> Option<Bitmap> {
    let info = libimage_client::probe(&media.data)?;
    let count = info.width as u64 * info.height as u64;
    if count == 0 || count > MOST_PIXELS {
        return None;
    }
    let mut pixels = vec![0u32; count as usize];
    let mut scratch = vec![0u8; info.scratch_needed as usize];
    libimage_client::decode(&media.data, &mut pixels, &mut scratch).ok()?;
    Some(Bitmap { width: info.width as usize, height: info.height as usize, pixels })
}

/// Kind and size in pixels of a file that can be inserted.
pub fn kind(data: &[u8]) -> Option<(&'static str, u32, u32)> {
    let kind = match data {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xFF, 0xD8, 0xFF, ..] => "jpeg",
        [b'G', b'I', b'F', b'8', ..] => "gif",
        [b'B', b'M', ..] => "bmp",
        _ => return None,
    };
    let info = libimage_client::probe(data)?;
    (info.width > 0 && info.height > 0).then_some((kind, info.width, info.height))
}
