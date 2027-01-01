// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Colours that follow the theme, and the theme itself.

use alloc::rc::Rc;
use alloc::string::String;

use libdocument::Colour;

/// The twelve colours of a theme, in the order of the files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// Text and ground, first the usual ones, then the second ones.
    Text,
    Ground,
    Text2,
    Ground2,
    Accent1,
    Accent2,
    Accent3,
    Accent4,
    Accent5,
    Accent6,
    Link,
    Visited,
}

impl Slot {
    pub const ALL: [Slot; 12] = [
        Slot::Text, Slot::Ground, Slot::Text2, Slot::Ground2, Slot::Accent1, Slot::Accent2,
        Slot::Accent3, Slot::Accent4, Slot::Accent5, Slot::Accent6, Slot::Link, Slot::Visited,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    /// 0xRRGGBB
    Rgb(u32),
    Theme(Slot),
}

/// A colour, made lighter or darker, and how much it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ink {
    pub base: Base,
    /// The lightness is multiplied by this many hundredths, 0 to 100.
    pub part: u8,
    /// And then this many hundredths are added, 0 to 100.
    pub add: u8,
    /// 255 covers everything.
    pub alpha: u8,
}

/// Set in a [`Colour::Rgb`] of a text whose colour belongs to the theme.
const THEMED: u32 = 24;

impl Ink {
    pub const fn rgb(colour: u32) -> Self {
        Self { base: Base::Rgb(colour & 0xFF_FFFF), part: 100, add: 0, alpha: 255 }
    }
    pub const fn theme(slot: Slot) -> Self {
        Self { base: Base::Theme(slot), part: 100, add: 0, alpha: 255 }
    }
    pub const fn lighter(self, part: u8, add: u8) -> Self {
        Self { part, add, ..self }
    }
    pub const fn clear(self, alpha: u8) -> Self {
        Self { alpha, ..self }
    }

    /// The colour that is drawn, 0xRRGGBB.
    pub fn resolve(&self, theme: &Theme) -> u32 {
        let base = match self.base {
            Base::Rgb(colour) => colour,
            Base::Theme(slot) => theme.colours[slot as usize],
        };
        if (self.part, self.add) == (100, 0) { base } else { lit(base, self.part, self.add) }
    }

    /// For a text. `libdocument` knows no themes, so the colour carries its slot above the
    /// 24 bits. [`crate::Whole::document`] resolves it. Texts cannot be half clear.
    pub fn to_text(self) -> Colour {
        Colour::Rgb(match self.base {
            Base::Rgb(_) => self.resolve(&Theme::default()),
            Base::Theme(slot) => (slot as u32 + 1) << THEMED | (self.part as u32) << 8 | self.add as u32,
        })
    }

    /// The other way round. Nothing for an automatic colour.
    pub fn of_text(colour: Colour) -> Option<Self> {
        let Colour::Rgb(value) = colour else { return None };
        Some(match (value >> THEMED).checked_sub(1).and_then(|n| Slot::ALL.get(n as usize)) {
            Some(slot) => Ink::theme(*slot).lighter((value >> 8 & 255) as u8, (value & 255) as u8),
            None => Ink::rgb(value),
        })
    }
}

/// Changes the lightness of a colour and keeps its hue.
fn lit(colour: u32, part: u8, add: u8) -> u32 {
    let [r, g, b] = [16, 8, 0].map(|s| (colour >> s & 255) as f64 / 255.);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let (light, span) = ((most + least) / 2., most - least);
    let full = if span == 0. { 0. } else { span / (1. - (2. * light - 1.).abs()) };
    let light = (light * part as f64 / 100. + add as f64 / 100.).clamp(0., 1.);
    let new = full.min(1.) * (1. - (2. * light - 1.).abs());
    let low = light - new / 2.;
    let channel = |v: f64| {
        let v = if span == 0. { light } else { low + (v - least) / span * new };
        (v.clamp(0., 1.) * 255. + 0.5) as u32
    };
    channel(r) << 16 | channel(g) << 8 | channel(b)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: String,
    /// 0xRRGGBB, by [`Slot`].
    pub colours: [u32; 12],
    /// For titles. Texts name it `+mj-lt`.
    pub heading: Rc<str>,
    /// For everything else, `+mn-lt`.
    pub body: Rc<str>,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            name: String::new(),
            colours: [
                0x1D1D1F, 0xFFFFFF, 0x3A3F47, 0xF2F3F5, 0x257DE0, 0xF47230, 0x00B894, 0xF2A600, 0x6A4CE2, 0xEC4647, 0x0B57D0, 0x6A4CE2,
            ],
            heading: Rc::from("Inter"),
            body: Rc::from("Inter"),
        }
    }
}

impl Theme {
    pub const HEADING: &'static str = "+mj-lt";
    pub const BODY: &'static str = "+mn-lt";

    /// The font that a name stands for.
    pub fn font<'a>(&'a self, name: &'a str) -> &'a str {
        match name {
            "" => &self.body,
            _ if name.starts_with("+mj") => &self.heading,
            _ if name.starts_with("+mn") => &self.body,
            _ => name,
        }
    }
}
