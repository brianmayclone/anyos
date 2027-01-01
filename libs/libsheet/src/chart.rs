//! Charts as they are kept in a sheet. They only name cells, the values are read when drawing.
use crate::{formula::Formula, place::At, sheet::Kept, style::Colour};
use alloc::{string::String, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Upright bars
    Columns,
    /// Lying bars
    Bars,
    Lines,
    Areas,
    Pie,
    Ring,
    /// Points with two numbers each, with or without lines
    Scatter { lines: bool },
    /// Places around a middle, whose values are far from it. Never stacked
    Net { filled: bool },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stack {
    #[default]
    Beside,
    Stacked,
    /// Stacked to 100 percent
    Full,
}

#[derive(Clone, Debug)]
pub enum Title {
    Text(String),
    Cell(Formula),
}

#[derive(Clone, Debug)]
pub struct Series {
    pub name: Option<Title>,
    /// References such as `Sheet1!$B$2:$B$9`
    pub values: Formula,
    /// Names below the bars, or the x values of a scatter chart
    pub categories: Option<Formula>,
    pub colour: Option<Colour>,
}

#[derive(Clone, Debug, Default)]
pub struct Axis {
    pub title: Option<String>,
    pub least: Option<f64>,
    pub most: Option<f64>,
    pub format: Option<String>,
    pub grid: bool,
    pub hidden: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Legend {
    None,
    #[default]
    Right,
    Bottom,
    Top,
    Left,
}

/// A corner in a cell, moved by EMU.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Corner {
    pub at: At,
    pub right: u32,
    pub down: u32,
}

#[derive(Clone, Debug)]
pub struct Chart {
    pub name: String,
    pub first: Corner,
    pub last: Corner,
    pub kind: Kind,
    pub stack: Stack,
    pub title: Option<Title>,
    pub series: Vec<Series>,
    pub across: Axis,
    pub up: Axis,
    pub legend: Legend,
    /// Values as numbers beside the bars or points
    pub labels: bool,
    /// The original, if it holds more than this
    pub kept: Option<Kept>,
}
