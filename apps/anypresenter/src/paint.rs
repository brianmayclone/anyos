// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Slides as pixels, for the board, the list, the templates and the show.

use alloc::vec::Vec;

use libpdfraster::Surface;
use libpdfwrite::Command;
use libslides::draw::{points, slide};
use libslides::Deck;
use libtypeset::slides::Slides;

/// Draws a slide so that it is `width` pixels wide, with its corner at `x` and `y`.
/// Everything beside it is left as it is, as long as shapes do not reach there.
pub fn slide_at(deck: &Deck, number: usize, supply: &mut Slides, surface: &mut Surface, x: f64, y: f64, width: f64) {
    let mut commands: Vec<Command> = Vec::new();
    slide(deck, number, supply, &mut commands);
    let scale = width / points(deck.width).max(1.);
    libpdfraster::paint(&commands, [scale, 0., 0., scale, x, y], surface);
}

/// The largest picture of a slide in `w` by `h` pixels. Empty placeholders say
/// what they are for only with `hints`.
pub fn fitted(deck: &Deck, number: usize, supply: &mut Slides, w: usize, h: usize, hints: bool) -> (usize, usize, Vec<u32>) {
    let part = (w as f64 / points(deck.width).max(1.)).min(h as f64 / points(deck.height).max(1.));
    let (width, height) = (((points(deck.width) * part + 0.5) as usize).clamp(1, w.max(1)), ((points(deck.height) * part + 0.5) as usize).clamp(1, h.max(1)));
    let mut pixels = alloc::vec![0xFFFF_FFFFu32; width * height];
    let before = (supply.prompts, core::mem::take(&mut supply.edited));
    supply.prompts = before.0.filter(|_| hints);
    slide_at(deck, number, supply, &mut Surface { pixels: &mut pixels, width, height }, 0., 0., width as f64);
    (supply.prompts, supply.edited) = before;
    (width, height, pixels)
}
