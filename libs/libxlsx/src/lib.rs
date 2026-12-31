//! XLSX, XLSM, XLTX and XLTM files, read and written.
//!
//! [`read`] fills a [`Workbook`] of `libsheet`. What the model has no place for stays in
//! its `kept` lists, macros and pictures as well, and [`write`] puts it back. Macros are never
//! run and nothing is loaded from outside the file. [`losses`] names what would not
//! survive being written.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod formats;
mod read;

pub use libopc::Error;
pub use read::{read, Read};

/// `Kept::format` of everything from these files.
pub const FORMAT: &str = "xlsx";

/// Names of kept things that only this library needs. All others stand for something the user
/// would miss, so other formats name them as a loss.
pub(crate) mod own {
    /// The whole file that was read
    pub const PACKAGE: &str = ".package";
    /// The part a sheet came from
    pub const PART: &str = ".part";
    /// Attributes of the protection of a sheet or workbook, with the hash of the password
    pub const PROTECTION: &str = ".protection";
    /// The names by which macros know the workbook and its sheets
    pub const CODE_NAME: &str = ".codeName";
}
