//! ODS files (OpenDocument spreadsheets), read and written.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod formula;
mod names;
mod number;
mod read;
mod write;

pub use libopc::Error;
pub use read::{read, Read};
pub use write::{losses, write, Kind};

/// How the parts of `kept` are marked that come from here.
pub const FORMAT: &str = "ods";

/// What a file had that is not in the workbook. The workbook remembers it, so that it is named
/// again when it is saved.
const LOST: &[&str] = &["changes", "condition", "drawing", "filter", "macros", "part", "pivotTable", "validation"];

fn key(name: &str) -> &'static str {
    LOST.iter().find(|key| **key == name).unwrap_or(&"part")
}

#[cfg(test)]
mod tests {
    use crate::{names::NAMES, number};
    use libopc::xml::{decode, Event, Reader, Writer};

    /// The code after it was a style of ODF.
    fn again(code: &str) -> String {
        let mut out = Writer::new();
        out.start("styles");
        for (name, uri) in NAMES {
            out.attr(&format!("xmlns:{name}"), uri);
        }
        number::write(&mut out, "N1", code);
        let bytes = out.finish();
        let text = decode(&bytes).unwrap();
        let mut reader = Reader::new(&text, NAMES);
        let mut formats = number::Formats::default();
        while let Some(event) = reader.more().unwrap() {
            if let Event::Start(tag) = event {
                formats.read(&tag, &mut reader).unwrap();
            }
        }
        formats.code("N1")
    }

    #[test]
    fn number_formats_survive() {
        for code in [
            "General", "0", "0.00", "#,##0", "#,##0.00", "0%", "0.00%", "0.00E+00", "0.0##", "00000", "# ?/?", "# ??/??", "#,##0.0,,",
            "m/d/yyyy", "h:mm", "h:mm:ss AM/PM", "[h]:mm:ss", "mm:ss.0", "dddd", "d-mmm-yy", "yyyy-mm-dd", "dd\\.mm\\.yyyy", "@",
            "0;-0", "0.0;[Red]-0.0", "0;-0;General", "[<100]0.0;[>=1000]0;0.00", "0\" kg\"",
        ] {
            assert_eq!(again(code), code);
        }
        // Other words for the same
        assert_eq!(again("#,##0.00\\ \"€\";[Red]\\-#,##0.00 €"), "#,##0.00\" €\";[Red]-#,##0.00\" €\"");
        assert_eq!(again("[$€-407]\\ 0"), "\"€ \"0");
    }
}
