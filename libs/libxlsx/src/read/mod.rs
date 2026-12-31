//! Reading a workbook.
mod colour;
mod comments;
mod condition;
mod extras;
mod sheet;
mod strings;
mod styles;
mod tag;
mod workbook;

pub use workbook::{read, Read};

use alloc::string::String;
use libopc::{xml, Error, Package};

/// Short names of the namespaces, for both variants of the standard.
pub(crate) const NAMES: &[(&str, &str)] = &[
    ("x", "http://schemas.openxmlformats.org/spreadsheetml/2006/main"),
    ("x", "http://purl.oclc.org/ooxml/spreadsheetml/main"),
    ("r", "http://schemas.openxmlformats.org/officeDocument/2006/relationships"),
    ("r", "http://purl.oclc.org/ooxml/officeDocument/relationships"),
    ("a", "http://schemas.openxmlformats.org/drawingml/2006/main"),
    ("a", "http://purl.oclc.org/ooxml/drawingml/main"),
];

/// The text of a part.
fn text(package: &Package, part: &str) -> Result<String, Error> {
    let bytes = package.read(part)?;
    Ok(xml::decode(&bytes)?.into_owned())
}
