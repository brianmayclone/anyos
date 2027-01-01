//! Draws the charts of a sheet. [`Data::read`] takes the values from the cells and
//! [`draw`] makes filled shapes and texts of them. The window turns these into pixels,
//! printing turns them into a page, so both always look the same.
//!
//! Places are in the unit of the caller. `scale` says how many of them are 1/96 inch.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod data;
mod layout;
mod marks;
mod net;
mod pen;
mod scale;
mod suggest;

pub use data::{Data, Series};
pub use scale::Scale;
pub use suggest::suggest;

use alloc::{string::String, vec::Vec};

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// A closed outline without holes. `alpha` goes from 0 to 255.
    Fill { points: Vec<[f64; 2]>, colour: u32, alpha: u8 },
    /// `at` is the left end of the foot line.
    Text { at: [f64; 2], size: f64, bold: bool, colour: u32, text: String },
}

/// How wide a text is. `size` is the height of the font in the unit of the caller.
pub trait Measure {
    fn width(&self, text: &str, size: f64, bold: bool) -> f64;
}

#[derive(Clone, Copy, Debug)]
pub struct Colours {
    pub paper: u32,
    pub ink: u32,
    pub quiet: u32,
    pub grid: u32,
    pub series: [u32; 8],
}

impl Colours {
    /// The order is fixed, neighbours can be told apart with weak colour vision too.
    pub const LIGHT: Colours = Colours {
        paper: 0xffffff,
        ink: 0x191919,
        quiet: 0x666666,
        grid: 0xe7e7e7,
        series: [0x257de0, 0xf47230, 0x00b894, 0xf2a600, 0xee7fac, 0x008a17, 0x6a4ce2, 0xec4647],
    };
    pub const DARK: Colours = Colours {
        paper: 0x191919,
        ink: 0xefefef,
        quiet: 0x9c9c9c,
        grid: 0x303030,
        series: [0x338ced, 0xe76624, 0x00a888, 0xd28e05, 0xe24d8b, 0x0aac23, 0x9887ef, 0xeb6263],
    };
    /// More than eight parts repeat the colours, but paler each time.
    pub(crate) fn of(&self, number: usize) -> u32 {
        let pale = (number / self.series.len()).min(3) as u32 * 70;
        let (a, b) = (self.series[number % self.series.len()], self.paper);
        let part = |shift: u32| (((a >> shift & 255) * (255 - pale) + (b >> shift & 255) * pale) / 255) << shift;
        part(16) | part(8) | part(0)
    }
}

/// All shapes of a chart, the ones behind first. Nothing lies outside of `size`.
pub fn draw(chart: &libsheet::chart::Chart, data: &Data, size: (f64, f64), scale: f64, colours: &Colours, measure: &dyn Measure) -> Vec<Shape> {
    layout::draw(chart, data, size, scale, colours, measure)
}
