// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Formatting of letters and paragraphs. Each value comes in two forms: with
//! `Option` as a style or a text sets it ([`Letters`], [`Para`]), and complete as
//! the layout uses it ([`Look`], [`Shape`]). `None` leaves the value to the layer below.

use alloc::rc::Rc;
use alloc::vec::Vec;

use crate::length::{Length, HALF_POINT};

/// Makes both forms of a set of values, and what leads from one to the other.
macro_rules! layered {
    ($(#[$about:meta])* $own:ident => $whole:ident { $($(#[$doc:meta])* $name:ident: $kind:ty = $usual:expr,)* }) => {
        $(#[$about])*
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct $own { $($(#[$doc])* pub $name: Option<$kind>,)* }

        /// The same with a value for everything.
        #[derive(Clone, Debug, PartialEq)]
        pub struct $whole { $($(#[$doc])* pub $name: $kind,)* }

        impl Default for $whole {
            fn default() -> Self {
                Self { $($name: $usual,)* }
            }
        }

        impl $own {
            pub fn is_empty(&self) -> bool {
                true $(&& self.$name.is_none())*
            }
            /// Takes over what `other` sets.
            pub fn put(&mut self, other: &Self) {
                $(if other.$name.is_some() { self.$name = other.$name.clone(); })*
            }
            /// Keeps only what both set to the same value.
            pub fn common(&mut self, other: &Self) {
                $(if self.$name != other.$name { self.$name = None; })*
            }
        }

        impl $whole {
            pub fn put(&mut self, own: &$own) {
                $(if let Some(value) = &own.$name { self.$name = value.clone(); })*
            }
            /// What differs from `below`, as own values.
            pub fn beyond(&self, below: &Self) -> $own {
                $own { $($name: (self.$name != below.$name).then(|| self.$name.clone()),)* }
            }
        }
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Colour {
    /// Black on light ground, white on dark one. As a ground: none.
    #[default]
    Auto,
    /// 0xRRGGBB
    Rgb(u32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
    Thick,
    Dotted,
    Dashed,
    Wave,
    /// Single, but not under spaces.
    Words,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shift {
    #[default]
    None,
    Super,
    Sub,
}

layered! {
    /// Own values of letters.
    Letters => Look {
        font: Rc<str> = Rc::from(""),
        /// In half points.
        size: u16 = 24,
        bold: bool = false,
        italic: bool = false,
        strike: bool = false,
        underline: Underline = Underline::None,
        shift: Shift = Shift::None,
        caps: bool = false,
        small_caps: bool = false,
        /// Part of the text, but not shown.
        hidden: bool = false,
        colour: Colour = Colour::Auto,
        ground: Colour = Colour::Auto,
        /// More room after each letter, or less.
        spacing: Length = 0,
        /// As in "de-DE", empty if unknown.
        language: Rc<str> = Rc::from(""),
    }
}

impl Look {
    /// The size at which the letters are drawn.
    pub fn em(&self) -> Length {
        let em = self.size.clamp(2, 3276) as Length * HALF_POINT;
        if self.shift == Shift::None { em } else { em / 3 * 2 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Centre,
    Right,
    Justify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineHeight {
    /// In 240ths of the height of the letters.
    Factor(i32),
    AtLeast(Length),
    Exactly(Length),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabKind {
    #[default]
    Left,
    Centre,
    Right,
    Decimal,
    /// Takes away a stop of the style.
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tab {
    /// From the left edge of the text.
    pub at: Length,
    pub kind: TabKind,
    /// Fills the gap, usually with dots.
    pub leader: Option<char>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Border {
    /// 0 is no line.
    pub width: Length,
    pub colour: Colour,
    /// Between the line and the text.
    pub gap: Length,
}

/// Lines around a paragraph, a cell or a page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Borders {
    pub top: Border,
    pub left: Border,
    pub bottom: Border,
    pub right: Border,
}

impl Borders {
    pub fn is_none(&self) -> bool {
        [self.top, self.left, self.bottom, self.right].iter().all(|b| b.width == 0)
    }
}

/// The place in a list. Numbers count from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub list: usize,
    pub level: u8,
}

layered! {
    /// Own values of a paragraph.
    Para => Shape {
        align: Align = Align::Left,
        left: Length = 0,
        right: Length = 0,
        /// Added to `left` for the first line, often negative.
        first: Length = 0,
        before: Length = 0,
        after: Length = 0,
        /// No room between neighbours of the same style.
        close: bool = false,
        line: LineHeight = LineHeight::Factor(240),
        /// Stays on the page of the next paragraph.
        keep_next: bool = false,
        /// All lines on one page.
        keep_lines: bool = false,
        /// No single line at the top or bottom of a page.
        widows: bool = true,
        page_before: bool = false,
        /// From 0 for headings, 9 for text.
        outline: u8 = 9,
        tabs: Vec<Tab> = Vec::new(),
        borders: Borders = Borders::default(),
        ground: Colour = Colour::Auto,
        /// `Some(None)` takes a paragraph out of the list of its style.
        item: Option<Item> = None,
    }
}
