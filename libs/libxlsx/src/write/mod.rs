//! Writing a workbook.
mod chart;
mod condition;
mod comments;
mod drawing;
mod extras;
mod kept;
mod pivot;
mod sheet;
mod strings;
mod styles;
mod theme;
mod workbook;

pub use workbook::{losses, write, Kind};

use alloc::{format, string::{String, ToString}};

pub(crate) const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
pub(crate) const LINKS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The shortest text that gives the same number again.
fn number(value: f64) -> String {
    if value != 0.0 && !(1e-6..1e18).contains(&value.abs()) { format!("{value:e}") } else { value.to_string() }
}

fn bit(on: bool) -> &'static str {
    if on { "1" } else { "0" }
}
