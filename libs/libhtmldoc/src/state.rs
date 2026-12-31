// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What holds for the text inside of an element, and how CSS changes it.

use alloc::rc::Rc;

use libdocument::length::{HALF_POINT, INCH};
use libdocument::{Align, Border, Borders, Colour, Length, Letters, LineHeight, Para, Shift, StyleId, Underline};

use crate::css::{self, Values};
use crate::lists::Within;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Spaces {
    /// Several are one.
    #[default]
    Fold,
    /// Only new lines count.
    Lines,
    Keep,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub letters: Letters,
    pub para: Para,
    pub style: Option<StyleId>,
    pub link: Option<Rc<str>>,
    pub spaces: Spaces,
    pub hidden: bool,
    /// Text goes to the mark of a list item of Word.
    pub mark: bool,
    /// Spaces that a browser made unbreakable only to keep them.
    pub loose: bool,
    /// Something is painted behind the text.
    pub painted: bool,
    pub list: Option<Within>,
    /// The indent of further paragraphs in the same item.
    pub hang: Option<Length>,
    /// Ground of the cells in a table or a row.
    pub cells: Colour,
    pub header: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    Letters,
    Block,
    /// Tables, rows and cells, which take ground and lines for themselves.
    Table,
}

impl State {
    /// Values that belong to one block and not to the blocks inside of it.
    pub fn begin_block(&mut self) {
        let para = &mut self.para;
        (para.before, para.after, para.borders, para.page_before) = (None, None, None, None);
    }

    fn em(&self, usual: u16) -> Length {
        Length::from(self.letters.size.unwrap_or(usual)) * HALF_POINT
    }

    /// `usual` is the size of the letters if nothing sets it.
    pub fn apply(&mut self, values: &Values, place: Place, usual: u16) {
        // Lengths of the same element count in the new size.
        for (_, value) in values.iter().filter(|v| v.0 == "font-size") {
            self.letters.size = css::size(value, self.letters.size.unwrap_or(usual)).or(self.letters.size);
        }
        let em = self.em(usual);
        for (name, value) in values {
            self.letter(name, value, em);
            if place == Place::Letters {
                if let ("background" | "background-color" | "mso-highlight", Some(ground)) = (name.as_str(), css::ground(value)) {
                    self.letters.ground = Some(ground);
                    self.painted |= ground != Colour::Auto;
                }
                continue;
            }
            self.block(name, value, em);
            if place == Place::Block {
                self.around(name, value, em);
            }
        }
        if values.iter().any(|v| v.0 == "mso-line-height-rule" && v.1 == "exactly") {
            if let Some(LineHeight::AtLeast(height)) = self.para.line {
                self.para.line = Some(LineHeight::Exactly(height));
            }
        }
    }

    fn letter(&mut self, name: &str, value: &str, em: Length) {
        let letters = &mut self.letters;
        match name {
            "display" if value == "none" => self.hidden = true,
            "mso-hide" if value == "all" => self.hidden = true,
            "mso-list" if value == "ignore" => self.mark = true,
            "color" if self.link.is_none() => {
                if let Some(colour) = css::colour(value) {
                    letters.colour = Some(if colour == Colour::Rgb(0) { Colour::Auto } else { colour });
                }
            }
            "font-weight" => match (value, css::number(value)) {
                ("bold" | "bolder", _) => letters.bold = Some(true),
                ("normal" | "lighter", _) => letters.bold = Some(false),
                (_, Some((weight, ""))) => letters.bold = Some(weight >= 600_000),
                _ => {}
            },
            "font-style" => letters.italic = Some(value.starts_with("italic") || value.starts_with("oblique")),
            "font-family" => letters.font = family(value).or(letters.font.take()),
            "text-decoration" | "text-decoration-line" => {
                letters.strike = Some(value.contains("line-through"));
                if self.link.is_none() {
                    letters.underline = Some(match () {
                        _ if !value.contains("underline") => Underline::None,
                        _ if value.contains("double") => Underline::Double,
                        _ if value.contains("dotted") => Underline::Dotted,
                        _ if value.contains("dashed") => Underline::Dashed,
                        _ if value.contains("wavy") => Underline::Wave,
                        _ => Underline::Single,
                    });
                }
            }
            "vertical-align" => match value {
                "super" => letters.shift = Some(Shift::Super),
                "sub" => letters.shift = Some(Shift::Sub),
                "baseline" => letters.shift = Some(Shift::None),
                _ => {}
            },
            "text-transform" => letters.caps = Some(value == "uppercase"),
            "font-variant" | "font-variant-caps" => letters.small_caps = Some(value.contains("small-caps")),
            "letter-spacing" => {
                let spacing = if value == "normal" { Some(0) } else { css::length(value, em) };
                letters.spacing = spacing.map(|s| s.clamp(-INCH, INCH)).or(letters.spacing);
            }
            "white-space" | "white-space-collapse" => {
                self.spaces = match value {
                    "pre" | "pre-wrap" | "break-spaces" | "preserve" => Spaces::Keep,
                    "pre-line" | "preserve-breaks" => Spaces::Lines,
                    _ => Spaces::Fold,
                }
            }
            _ => {}
        }
    }

    /// Alignment and distance between lines, which cells hand on to their text.
    fn block(&mut self, name: &str, value: &str, em: Length) {
        match name {
            "text-align" => self.para.align = align(value).or(self.para.align),
            "line-height" => {
                self.para.line = match css::number(value) {
                    // Letters are some 1.2 times as high as their size.
                    Some((factor, "")) if factor > 0 => Some(LineHeight::Factor((factor / 5).clamp(48, 2400) as i32)),
                    Some((share, "%")) if share > 0 => Some(LineHeight::Factor((share * 240 / 100_000).clamp(48, 2400) as i32)),
                    Some(_) => css::length(value, em).filter(|l| *l > 0).map(LineHeight::AtLeast),
                    None => None,
                }
            }
            _ => {}
        }
    }

    fn around(&mut self, name: &str, value: &str, em: Length) {
        let near = |length: Option<Length>| length.map(|l| l.clamp(-4 * INCH, 4 * INCH));
        let para = &mut self.para;
        match name {
            "margin" => {
                let [top, right, bottom, left] = css::sides(value, em).map(near);
                (para.before, para.after) = (top.map(|l| l.max(0)), bottom.map(|l| l.max(0)));
                add(&mut para.left, left);
                add(&mut para.right, right);
            }
            "margin-top" => para.before = near(css::length(value, em)).map(|l| l.max(0)),
            "margin-bottom" => para.after = near(css::length(value, em)).map(|l| l.max(0)),
            "margin-left" | "margin-inline-start" => add(&mut para.left, near(css::length(value, em))),
            "margin-right" | "margin-inline-end" => add(&mut para.right, near(css::length(value, em))),
            "text-indent" => para.first = near(css::length(value, em)).or(para.first),
            "background" | "background-color" => {
                if let Some(ground) = css::ground(value) {
                    para.ground = Some(ground);
                    self.painted |= ground != Colour::Auto;
                }
            }
            "page-break-before" | "break-before" if matches!(value, "always" | "page") => para.page_before = Some(true),
            _ => {
                let mut borders = para.borders.unwrap_or_default();
                if lines(name, value, em, &mut |side, line| set(&mut borders, side, line)) {
                    para.borders = Some(borders);
                }
            }
        }
    }
}

fn add(to: &mut Option<Length>, length: Option<Length>) {
    if let Some(length) = length {
        *to = Some((to.unwrap_or(0) + length).clamp(-4 * INCH, 6 * INCH));
    }
}

fn set(borders: &mut Borders, side: usize, line: Border) {
    *[&mut borders.top, &mut borders.right, &mut borders.bottom, &mut borders.left][side] = line;
}

/// Gives each side that `border` or `border-left` names: top, right, bottom, left.
pub fn lines(name: &str, value: &str, em: Length, put: &mut dyn FnMut(usize, Border)) -> bool {
    let Some(side) = name.strip_prefix("border") else { return false };
    let Some(line) = css::border(value, em) else { return false };
    let sides = match side {
        "" => 0..4,
        "-top" => 0..1,
        "-right" => 1..2,
        "-bottom" => 2..3,
        "-left" => 3..4,
        _ => return false,
    };
    sides.for_each(|side| put(side, line));
    true
}

pub fn align(value: &str) -> Option<Align> {
    Some(match value {
        "left" | "start" => Align::Left,
        "center" | "-webkit-center" => Align::Centre,
        "right" | "end" => Align::Right,
        "justify" => Align::Justify,
        _ => return None,
    })
}

pub const FIXED: &str = "JetBrains Mono";

/// The first font of the list. General names leave the choice to the document.
pub fn family(value: &str) -> Option<Rc<str>> {
    let first = value.split(',').next()?.trim().trim_matches(['"', '\'']).trim();
    match first.to_ascii_lowercase().as_str() {
        "monospace" | "ui-monospace" => Some(Rc::from(FIXED)),
        "" | "serif" | "sans-serif" | "system-ui" | "-apple-system" | "blinkmacsystemfont" | "inherit" | "initial" | "cursive" | "fantasy" => None,
        _ if first.len() > 100 || first.chars().any(char::is_control) => None,
        _ => Some(Rc::from(first)),
    }
}
