// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Pages of `libdocument` with the fonts of the system. [`Fonts`] measures for the
//! layout, [`Screen`] draws pages into pixels, [`pdf`] makes a file for the printer.
//! All of them use the same faces, so what is printed is what the window showed.
#![cfg_attr(not(any(test, feature = "host")), no_std)]
extern crate alloc;

#[cfg(feature = "decode")]
pub mod decode;
mod fonts;
mod pdf;
mod pictures;
mod screen;
#[cfg(feature = "slides")]
pub mod slides;

pub use fonts::{Family, Fonts, System};
pub use pdf::pdf;
pub use pictures::{Bitmap, Pictures};
pub use screen::Screen;

use libdocument::layout::Run;
use libdocument::Colour;

const LINK: u32 = 0x0B57D0;

/// The colour of letters. Links have their own unless the document says otherwise.
fn ink(run: &Run) -> u32 {
    match run.look.colour {
        Colour::Rgb(colour) => colour,
        Colour::Auto if run.link => LINK,
        // Automatic letters stay legible on a dark ground.
        Colour::Auto => match run.look.ground {
            Colour::Rgb(ground) if bright(ground) < 110 => 0xFFFFFF,
            _ => 0,
        },
    }
}

fn bright(colour: u32) -> u32 {
    ((colour >> 16 & 255) * 299 + (colour >> 8 & 255) * 587 + (colour & 255) * 114) / 1000
}
