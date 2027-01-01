// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Texts of shapes, and the formatting of their levels.

use alloc::rc::Rc;
use alloc::vec::Vec;

use libdocument::{Block, Length, Letters, Para, Paragraph, StyleId};

pub const LEVELS: usize = 9;

/// Formatting of one level. A bullet is the `item` of `para`, a number in `Deck::lists`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Level {
    pub letters: Letters,
    pub para: Para,
}

pub type Levels = [Level; LEVELS];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Anchor {
    #[default]
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// Goes beyond the shape if it is too long.
    #[default]
    None,
    /// The letters become smaller.
    Shrink,
    /// The shape becomes higher.
    Grow,
}

/// A text. `None` takes the value of the placeholder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Text {
    /// Paragraphs only. The style of a paragraph is its level: `StyleId(0)` to `StyleId(8)`,
    /// `None` is the first one. Colours are made with [`crate::Ink::to_text`].
    pub blocks: Vec<Block>,
    pub levels: Option<Rc<Levels>>,
    /// Room on the left, top, right and bottom.
    pub inset: Option<[Length; 4]>,
    pub anchor: Option<Anchor>,
    /// Breaks lines at the edge of the shape.
    pub wrap: Option<bool>,
    pub fit: Option<Fit>,
}

impl Text {
    pub fn new(text: &str) -> Self {
        Self { blocks: text.split('\n').map(Block::text).collect(), ..Default::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.iter().all(|b| !matches!(b, Block::Paragraph(p) if !p.is_empty()))
    }

    /// The letters alone, one line for each paragraph.
    pub fn plain(&self) -> alloc::string::String {
        plain(&self.blocks)
    }
}

pub fn plain(blocks: &[Block]) -> alloc::string::String {
    let lines: Vec<&str> = blocks.iter().filter_map(|b| if let Block::Paragraph(p) = b { Some(p.text()) } else { None }).collect();
    lines.join("\n")
}

pub fn level(paragraph: &Paragraph) -> usize {
    paragraph.style.map_or(0, |s| s.0 as usize).min(LEVELS - 1)
}

pub fn at_level(text: &str, level: usize) -> Block {
    Block::Paragraph(Rc::new(Paragraph::styled(text, StyleId(level.min(LEVELS - 1) as u32))))
}
