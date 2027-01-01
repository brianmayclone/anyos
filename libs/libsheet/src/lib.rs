//! The core of anyCal: workbooks with cells, formulas and their results. It knows no
//! file format and no window. Readers fill a [`Workbook`] with its `load_…`
//! functions, programs change it with [`edit`], and `calc` keeps the results right.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod calc;
pub mod chart;
pub mod collate;
pub mod edit;
pub mod formula;
mod functions;
pub mod loss;
pub mod picture;
pub mod pivot;
pub mod place;
pub mod rules;
pub mod sheet;
pub mod show;
pub mod style;
pub mod value;
pub mod workbook;

pub use formula::{Formula, Grammar};
pub use loss::Loss;
pub use place::{Area, At};
pub use sheet::{Cell, Sheet, SheetId};
pub use style::{Style, StyleId};
pub use value::{Error, Value};
pub use workbook::Workbook;
