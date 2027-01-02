// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Places the text of a shape. The window asks the result where a letter is, and
//! [`crate::draw`] draws it.

use libdocument::layout::{Layout, Measure, Page};
use libdocument::{Align, Block, Document, Length, Lists};

use crate::text::{Anchor, Fit};
use crate::whole::Whole;

/// Sizes that are tried for a text that is too long, in thousandths.
const SIZES: [u32; 13] = [1000, 925, 850, 775, 700, 625, 550, 475, 400, 350, 300, 275, 250];

pub struct Laid {
    /// With the colours and sizes that are seen.
    pub document: Document,
    /// One page with the text at its upper left corner.
    pub layout: Layout,
    /// From the corner of the shape to the corner of the page.
    pub x: Length,
    pub y: Length,
    pub height: Length,
    /// Thousandths of the sizes that the text has.
    pub size: u32,
}

impl Laid {
    pub fn page(&self) -> Option<&Page> {
        self.layout.pages.first()
    }
}

pub fn lay(whole: &Whole, blocks: &[Block], lists: &Lists, measure: &mut dyn Measure) -> Laid {
    let (wide, high) = whole.room();
    let sizes = if whole.fit == Fit::Shrink { &SIZES[..] } else { &SIZES[..1] };
    let mut found = None;
    for size in sizes {
        let document = whole.document(blocks, lists, *size);
        let layout = Layout::new(&document, measure);
        let height = layout.pages.first().map_or(0, height);
        found = Some((document, layout, height, *size));
        if height <= high {
            break;
        }
    }
    let (document, layout, height, size) = found.unwrap_or_default();
    let [left, top, right, _] = whole.inset;
    // Without breaks the page is wider than the shape, and its text stands where it is aligned.
    let spare = whole.place.area.w - left - right - wide;
    let first = document.body.iter().find_map(|b| if let Block::Paragraph(p) = b { Some(libdocument::layout::shape(&document, p).align) } else { None });
    let x = left + if whole.wrap { 0 } else {
        match first {
            Some(Align::Centre) => spare / 2,
            Some(Align::Right) => spare,
            _ => 0,
        }
    };
    let y = top + match whole.anchor {
        Anchor::Top => 0,
        Anchor::Middle => (high - height) / 2,
        Anchor::Bottom => high - height,
    };
    Laid { document, layout, x, y, height, size }
}

/// To the lower edge of the last line or cell.
fn height(page: &Page) -> Length {
    let lines = page.lines().map(|(_, line, _, y)| y + line.height);
    lines.chain(page.cells.iter().map(|c| c.area.bottom())).max().unwrap_or(0)
}
