//! Reading a workbook.
mod chart;
mod colour;
mod comments;
mod condition;
mod extras;
mod pivot;
mod sheet;
mod strings;
mod styles;
mod tag;
mod workbook;

pub(crate) use pivot::{others as other_caches, HOWS};
pub(crate) use strings::unescape;
pub(crate) use chart::{Anchor, Files};
pub use colour::INDEXED;
pub use sheet::{column_width, parts};
pub use workbook::{read, Read};

use alloc::{string::String, vec::Vec};
use libopc::{xml, Error, Package};

/// Short names of the namespaces, for both variants of the standard.
pub(crate) const NAMES: &[(&str, &str)] = &[
    ("x", "http://schemas.openxmlformats.org/spreadsheetml/2006/main"),
    ("x", "http://purl.oclc.org/ooxml/spreadsheetml/main"),
    ("r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships"),
    ("r", "http://purl.oclc.org/ooxml/officeDocument/relationships"),
    ("a", "http://schemas.openxmlformats.org/drawingml/2006/main"),
    ("a", "http://purl.oclc.org/ooxml/drawingml/main"),
    ("c", "http://schemas.openxmlformats.org/drawingml/2006/chart"),
    ("c", "http://purl.oclc.org/ooxml/drawingml/chart"),
    ("xdr", "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"),
    ("xdr", "http://purl.oclc.org/ooxml/drawingml/spreadsheetDrawing"),
];

/// The drawing of a sheet as it was in the file.
pub(crate) fn anchors(package: &Package, part: &str, book: &libsheet::Workbook, sheet: libsheet::SheetId, files: Option<&mut Files>) -> Result<Vec<chart::Anchor>, Error> {
    let main = package.related("", "officeDocument")?.ok_or(Error::Missing)?;
    let palette = colour::Palette::read(package, package.related(&main, "theme")?.as_deref())?;
    chart::anchors(package, part, book, sheet, &palette, files)
}

/// The looks of conditional formats, see [`styles::looks`].
pub(crate) fn looks(package: &Package) -> Result<(Vec<libsheet::sheet::Look>, Vec<String>, Option<String>), Error> {
    let main = package.related("", "officeDocument")?.ok_or(Error::Missing)?;
    let palette = colour::Palette::read(package, package.related(&main, "theme")?.as_deref())?;
    match package.related(&main, "styles")? {
        Some(part) => styles::looks(package, &part, palette),
        None => Ok(Default::default()),
    }
}

/// The comments of a part as they were in the file.
pub(crate) fn notes(package: &Package, part: &str) -> Result<Vec<(libsheet::At, (String, String))>, Error> {
    comments::read(package, part, &colour::Palette::default())
}

/// The text of a part.
pub(crate) fn text(package: &Package, part: &str) -> Result<String, Error> {
    let bytes = package.read(part)?;
    Ok(xml::decode(&bytes)?.into_owned())
}
