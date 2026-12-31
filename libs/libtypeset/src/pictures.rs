// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Decoded pictures of a document. The program gives the decoder.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::vec::Vec;

use libdocument::{Document, Media};

/// Pixels of all decoded pictures together.
const MOST: usize = 48 << 20;

/// Pixels are 0xAARRGGBB, not multiplied.
pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

pub struct Pictures {
    decode: Box<dyn Fn(&Media) -> Option<Bitmap>>,
    /// By the address of the file, which is held so that it stays the same.
    known: BTreeMap<usize, (Rc<Vec<u8>>, Option<Rc<Bitmap>>)>,
}

impl Pictures {
    pub fn new(decode: impl Fn(&Media) -> Option<Bitmap> + 'static) -> Self {
        Self { decode: Box::new(decode), known: BTreeMap::new() }
    }

    pub fn get(&mut self, document: &Document, media: usize) -> Option<Rc<Bitmap>> {
        let media = document.media.get(media)?;
        let key = Rc::as_ptr(&media.data) as usize;
        if let Some((_, known)) = self.known.get(&key) {
            return known.clone();
        }
        let sound = |b: &Bitmap| b.width > 0 && b.height > 0 && b.width.checked_mul(b.height) == Some(b.pixels.len());
        let new = (self.decode)(media).filter(sound).map(Rc::new);
        let used: usize = self.known.values().filter_map(|k| k.1.as_ref()).map(|b| b.pixels.len()).sum();
        if used + new.as_ref().map_or(0, |b| b.pixels.len()) > MOST {
            self.known.clear();
        }
        self.known.insert(key, (media.data.clone(), new.clone()));
        new
    }
}

/// The part of a picture that is left after cutting: left, top, right and bottom.
pub(crate) fn part(bitmap: &Bitmap, crop: [i32; 4]) -> [usize; 4] {
    let cut = |n: usize, size: usize| size * crop[n].clamp(0, 1000) as usize / 1000;
    let (left, top) = (cut(0, bitmap.width).min(bitmap.width - 1), cut(1, bitmap.height).min(bitmap.height - 1));
    let right = (bitmap.width - cut(2, bitmap.width)).max(left + 1);
    [left, top, right, (bitmap.height - cut(3, bitmap.height)).max(top + 1)]
}
