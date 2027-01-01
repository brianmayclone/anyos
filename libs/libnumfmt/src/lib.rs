//! Number formats of spreadsheets, dates, and numbers as people type them.
//!
//! [`show`] turns a number and a format such as `#,##0.00` into text, [`input`] reads
//! what somebody typed. Formats always have the English form of XLSX files, a [`Locale`]
//! gives the separators and names. The code knows no cells and no window.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod code;
pub mod date;
pub mod digits;
pub mod input;
pub mod locale;
mod show;

pub use digits::{exact, general};
pub use locale::Locale;
pub use show::{as_shown, show, show_text, Shown};
