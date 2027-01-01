//! Reading a workbook.
mod cells;
mod chart;
mod condition;
mod extras;
pub mod pivot;
mod settings;
mod styles;
mod text;
mod units;
mod workbook;

pub use workbook::{read, Read};
