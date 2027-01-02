// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Slides, and what they are made from.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::length::INCH;
use libdocument::{About, Block, Kept, Length, Lists, Loss, Media};

use crate::ink::Theme;
use crate::shape::{Fill, Shape};
use crate::text::Levels;

/// Copies are cheap, as slides, layouts and masters are shared until one changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Deck {
    pub width: Length,
    pub height: Length,
    pub slides: Vec<Rc<Slide>>,
    pub masters: Vec<Rc<Master>>,
    /// Below the texts of all masters.
    pub levels: Levels,
    /// Bullets and numbers of all texts, see `Para::item`.
    pub lists: Lists,
    pub media: Vec<Media>,
    pub about: About,
    /// Starts again after the last slide.
    pub repeat: bool,
    pub losses: Vec<Loss>,
    pub kept: Vec<Rc<Kept>>,
    /// The next number for a slide, never given twice.
    next: u32,
}

/// Title, body and everything else have their own texts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Master {
    pub name: String,
    pub theme: Theme,
    pub ground: Fill,
    pub shapes: Vec<Rc<Shape>>,
    pub title: Levels,
    pub body: Levels,
    pub other: Levels,
    pub layouts: Vec<Rc<Layout>>,
    pub kept: Vec<Rc<Kept>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayoutKind {
    Title,
    #[default]
    TitleBody,
    Section,
    TwoBodies,
    Comparison,
    TitleOnly,
    Blank,
    PictureText,
    /// Known by its name only.
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub name: String,
    pub kind: LayoutKind,
    /// `None` takes the one of the master.
    pub ground: Option<Fill>,
    pub shapes: Vec<Rc<Shape>>,
    /// Draws the shapes of the master that are no placeholders.
    pub with_master: bool,
    pub kept: Vec<Rc<Kept>>,
}

impl Default for Layout {
    fn default() -> Self {
        Self { name: String::new(), kind: LayoutKind::default(), ground: None, shapes: Vec::new(), with_master: true, kept: Vec::new() }
    }
}

/// The layout of a slide: number of the master, and of the layout in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayoutId {
    pub master: usize,
    pub layout: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Slide {
    /// Stays with the slide when it moves. [`Deck::add`] gives it.
    pub id: u32,
    /// Empty if nobody has named it.
    pub name: String,
    pub layout: LayoutId,
    pub ground: Option<Fill>,
    /// From the back to the front.
    pub shapes: Vec<Rc<Shape>>,
    /// Draws the shapes of layout and master that are no placeholders.
    pub with_master: bool,
    pub notes: Vec<Block>,
    /// Left out in the show.
    pub hidden: bool,
    pub change: Transition,
    /// In the order in which they run.
    pub builds: Vec<Build>,
    pub kept: Vec<Rc<Kept>>,
}

impl Default for Slide {
    fn default() -> Self {
        Self {
            id: 0, name: String::new(), layout: LayoutId::default(), ground: None, shapes: Vec::new(), with_master: true,
            notes: Vec::new(), hidden: false, change: Transition::default(), builds: Vec::new(), kept: Vec::new(),
        }
    }
}

/// Where something moves to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    #[default]
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Effect {
    #[default]
    None,
    /// For a slide also through black.
    Fade { black: bool },
    Push(Way),
    Wipe(Way),
    /// The new one lies on top of the old one.
    Cover(Way),
    /// The old one is taken away.
    Uncover(Way),
    Zoom,
    /// Only for shapes: comes in from the edge.
    Fly(Way),
}

/// How a slide comes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transition {
    pub effect: Effect,
    /// Milliseconds.
    pub time: u32,
    /// Goes on by itself after this many milliseconds.
    pub after: Option<u32>,
    pub on_click: bool,
}

impl Default for Transition {
    fn default() -> Self {
        Self { effect: Effect::None, time: 700, after: None, on_click: true }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Start {
    #[default]
    Click,
    /// Together with the one before.
    With,
    After,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    #[default]
    In,
    Out,
    /// Draws attention and stays.
    Stress,
}

/// A shape that comes, goes or moves during the show.
#[derive(Clone, Debug, PartialEq)]
pub struct Build {
    pub shape: u32,
    /// Only this paragraph of its text.
    pub paragraph: Option<usize>,
    pub part: Part,
    pub effect: Effect,
    pub start: Start,
    pub delay: u32,
    pub time: u32,
}

impl Default for Deck {
    /// 13.33 by 7.5 inches, without a slide or a master.
    fn default() -> Self {
        Self {
            width: INCH * 40 / 3, height: INCH * 15 / 2, slides: Vec::new(), masters: Vec::new(), levels: Levels::default(), lists: Lists::default(),
            media: Vec::new(), about: About::default(), repeat: false, losses: Vec::new(), kept: Vec::new(), next: 1,
        }
    }
}

impl Deck {
    pub fn lose(&mut self, what: Loss) {
        if !self.losses.contains(&what) {
            self.losses.push(what);
        }
    }

    pub fn add_media(&mut self, kind: &str, data: Vec<u8>) -> usize {
        let same = self.media.iter().position(|m| m.kind == kind && *m.data == data);
        same.unwrap_or_else(|| {
            self.media.push(Media { kind: kind.into(), data: Rc::new(data) });
            self.media.len() - 1
        })
    }

    /// Puts a slide at a place and gives it a number of its own.
    pub fn add(&mut self, at: usize, mut slide: Slide) -> u32 {
        slide.id = self.next;
        self.next += 1;
        let id = slide.id;
        self.slides.insert(at.min(self.slides.len()), Rc::new(slide));
        id
    }

    pub fn place_of(&self, id: u32) -> Option<usize> {
        self.slides.iter().position(|s| s.id == id)
    }

    pub fn master(&self, id: LayoutId) -> Option<&Rc<Master>> {
        self.masters.get(id.master)
    }
    pub fn layout(&self, id: LayoutId) -> Option<&Rc<Layout>> {
        self.masters.get(id.master)?.layouts.get(id.layout)
    }
}
