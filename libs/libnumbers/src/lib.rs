//! Files of Numbers since 2013. Only reads, saving makes an XLSX or ODS file.
//!
//! `libiwork` opens the package and reads the tables, here they become a workbook. A sheet of
//! Numbers holds any number of tables, each of them becomes a sheet of its own. Formulas show the
//! result that the file holds and are named as a loss. There is no public specification, so what
//! is not understood is named as well.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod format;
mod look;
mod table;
mod workbook;

pub use workbook::{read, Read};

/// `Kept::format` of what these files have beyond the workbook.
pub const FORMAT: &str = "numbers";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// No file of Numbers
    NotAWorkbook,
    /// From Numbers '09 or older
    TooOld,
    /// The content needs a password.
    Encrypted,
    TooLarge,
    Damaged,
}

impl From<libiwork::Error> for Error {
    fn from(error: libiwork::Error) -> Error {
        match error {
            libiwork::Error::NotADocument => Error::NotAWorkbook,
            libiwork::Error::TooOld => Error::TooOld,
            libiwork::Error::Encrypted => Error::Encrypted,
            libiwork::Error::TooLarge => Error::TooLarge,
            libiwork::Error::Damaged => Error::Damaged,
        }
    }
}
