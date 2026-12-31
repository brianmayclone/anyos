//! XLS and XLT files of Excel 97 to 2003 after [MS-XLS]. Only reads, saving makes an XLSX or ODS file.
//!
//! What a file has beyond the workbook is named in [`Read::losses`], and named again
//! before saving. Macros are never run and nothing is loaded from outside the file.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod chart;
mod condition;
mod formula;
mod functions;
mod link;
mod record;
mod sheet;
mod styles;
mod text;
mod workbook;

pub use workbook::{read, Read};

/// `Kept::format` of what these files have beyond the workbook.
pub const FORMAT: &str = "xls";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// No XLS file
    NotAWorkbook,
    /// From Excel 95 or older
    TooOld,
    /// The content needs a password.
    Encrypted,
    TooLarge,
    Damaged,
}

impl From<libxlsx::Error> for Error {
    fn from(_: libxlsx::Error) -> Error {
        Error::TooLarge
    }
}

impl From<libole::Error> for Error {
    fn from(error: libole::Error) -> Error {
        match error {
            libole::Error::NotAContainer | libole::Error::Missing => Error::NotAWorkbook,
            libole::Error::TooLarge => Error::TooLarge,
            libole::Error::Damaged => Error::Damaged,
        }
    }
}
