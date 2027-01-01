// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Everything that lies on a slide.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use libdocument::layout::Rect;
use libdocument::{Kept, Length, Table};
use libpdfwrite::Path;

use crate::ink::Ink;
use crate::text::Text;

/// Groups inside of groups. Readers put what lies deeper into the last one.
pub const DEEPEST: usize = 16;

/// Full turn of [`Place::turn`].
pub const TURN: i32 = 360 * 60_000;

/// The box of a shape before it is turned around its middle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub area: Rect,
    /// Clockwise, in 60000ths of a degree.
    pub turn: i32,
    pub flip_h: bool,
    pub flip_v: bool,
}

impl Place {
    pub fn new(x: Length, y: Length, w: Length, h: Length) -> Self {
        Self { area: Rect { x, y, w, h }, ..Default::default() }
    }
}

/// What a placeholder is for. A shape of a slide takes what it does not say itself
/// from the placeholder of the same role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleKind {
    Title,
    /// The title of a first slide.
    CentredTitle,
    Subtitle,
    Body,
    /// Text, a picture, a table or anything else.
    Object,
    Picture,
    Table,
    Chart,
    Film,
    Date,
    Footer,
    Number,
    Header,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Role {
    pub kind: RoleKind,
    /// Tells several of the same kind apart.
    pub index: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Fill {
    #[default]
    None,
    Even(Ink),
    Gradient(Gradient),
    Picture { media: usize, crop: [i32; 4], tile: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    /// Places from 0 to 1000, rising.
    pub stops: Vec<(u16, Ink)>,
    /// Clockwise from left to right, in 60000ths of a degree. `None` goes from the
    /// middle to the corners.
    pub turn: Option<i32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dash {
    #[default]
    Solid,
    Dots,
    Dashes,
    Long,
    DashDot,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tip {
    #[default]
    None,
    Triangle,
    /// Two open strokes.
    Arrow,
    Stealth,
    Diamond,
    Circle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// `None` draws no line.
    pub ink: Option<Ink>,
    pub width: Length,
    pub dash: Dash,
    pub start: Tip,
    pub end: Tip,
    pub round: bool,
}

impl Default for Line {
    fn default() -> Self {
        Self { ink: None, width: 12_700, dash: Dash::Solid, start: Tip::None, end: Tip::None, round: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shadow {
    pub ink: Ink,
    pub blur: Length,
    pub away: Length,
    /// The direction, as in [`Place::turn`].
    pub turn: i32,
}

/// The edge of a shape.
#[derive(Clone, Debug, PartialEq)]
pub enum Outline {
    /// By its name in PPTX files, "roundRect" for example. Values that the file sets
    /// have their names too. What [`crate::outline::is_known`] denies is drawn as a rectangle.
    Named { name: Rc<str>, values: Vec<(Rc<str>, i32)> },
    Free(Rc<Vec<Piece>>),
}

impl Outline {
    pub fn named(name: &str) -> Self {
        Outline::Named { name: Rc::from(name), values: Vec::new() }
    }
}

impl Default for Outline {
    fn default() -> Self {
        Self::named("rect")
    }
}

/// A part of a free outline. Its points lie between 0 and `size`, y grows downwards.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub size: (f64, f64),
    pub path: Path,
    pub fill: bool,
    pub stroke: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A text box is a form without fill and line.
    Form(Outline),
    /// Cut to the outline.
    Picture { media: usize, crop: [i32; 4], outline: Outline },
    /// From the upper left to the lower right corner, unless it is flipped.
    Line(Outline),
    /// The places of the shapes inside refer to `inner`.
    Group { inner: Rect, shapes: Vec<Rc<Shape>> },
    Table(Rc<Table>),
    /// A film or a sound with its first picture.
    Film { media: usize, picture: Option<usize>, sound: bool },
    /// A chart, a diagram or something else that only its format knows. It is shown as
    /// its picture or as a frame with the label of `Shape::kept`.
    Other { picture: Option<usize> },
}

impl Default for Kind {
    fn default() -> Self {
        Kind::Form(Outline::default())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    /// Its number on the slide, from 1. Builds refer to it.
    pub id: u32,
    pub name: String,
    /// A description for people who do not see it.
    pub about: String,
    pub role: Option<Role>,
    pub kind: Kind,
    // `None` takes the value of the placeholder.
    pub place: Option<Place>,
    pub fill: Option<Fill>,
    pub line: Option<Line>,
    pub shadow: Option<Option<Shadow>>,
    pub text: Option<Text>,
    pub link: Option<Rc<str>>,
    pub hidden: bool,
    /// What the format knows and this library does not.
    pub kept: Option<Rc<Kept>>,
}

impl Shape {
    pub fn text_box(place: Place, text: &str) -> Self {
        Self { place: Some(place), text: Some(Text::new(text)), ..Default::default() }
    }

    /// Every shape in it, this one too.
    pub fn each(&self, visit: &mut dyn FnMut(&Shape)) {
        visit(self);
        if let Kind::Group { shapes, .. } = &self.kind {
            shapes.iter().for_each(|s| s.each(visit));
        }
    }
}

/// The next free number on a slide.
pub fn free_id(shapes: &[Rc<Shape>]) -> u32 {
    let mut most = 0;
    shapes.iter().for_each(|s| s.each(&mut |s| most = most.max(s.id)));
    most.saturating_add(1)
}
