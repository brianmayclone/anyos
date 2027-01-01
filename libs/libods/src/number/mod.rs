//! Number formats: a style with parts in ODF, a code such as `#,##0.00` everywhere else.
mod country;
mod read;
mod write;

pub use read::Formats;
pub use write::write;

/// The short date of the country: number 14 in Excel, `automatic-order` in ODF.
const SHORT_DATE: &str = "m/d/yyyy";
