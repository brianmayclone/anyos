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
mod write;

pub use libopc::Error;
pub use read::{read, Read};
pub use write::{losses, write, Kind};

/// What XLSX files have in common with the older XLS files.
pub mod common {
    pub use crate::formats::{built_in, paper};
    pub use crate::read::{column_width, parts, INDEXED};
    pub use libopc::Copies;
}

/// `Kept::format` of everything from these files.
pub const FORMAT: &str = "xlsx";

/// Kept name of a sheet that is no table but a chart or a dialog, with its part
pub(crate) const FOREIGN: &str = "foreign-sheet";
/// Kept name of a pivot table, with the id of its relationship
pub(crate) const PIVOT: &str = "pivotTable";

/// Names of kept things that only this library needs. All others stand for something the user
/// would miss, so other formats name them as a loss.
pub(crate) mod own {
    /// The whole file that was read
    pub const PACKAGE: &str = ".package";
    /// The part a sheet came from
    pub const PART: &str = ".part";
    /// Attributes of the protection of a sheet or workbook, with the hash of the password
    pub const PROTECTION: &str = ".protection";
    /// `drawing`, if there is nothing in it but charts and pictures that the workbook knows
    pub const CHARTS: &str = ".drawing";
    /// `legacyDrawing`: the boxes that show comments
    pub const BOXES: &str = ".legacyDrawing";
    /// The names by which macros know the workbook and its sheets
    pub const CODE_NAME: &str = ".codeName";
    /// `extLst` of the workbook with settings of other programs only
    pub const SETTINGS: &str = ".extLst";
}
