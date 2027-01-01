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
    fn dates_have_signs_and_no_numbers_between_their_parts() {
        for code in ["dd.mm.yyyy", "m/d/yyyy", "dddd, d. mmmm yyyy", "dd.mm.yyyy hh:mm"] {
            let mut out = Writer::new();
            out.start("styles");
            number::write(&mut out, "N1", code);
            let bytes = out.finish();
            let text = decode(&bytes).unwrap();
            assert!(!text.contains("number:number") && !text.contains("number:fraction"), "{code}: {text}");
        }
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
        assert_eq!(again("[$€-407]\\ 0"), "[$€-407] 0");
        assert_eq!(again("#,##0.00\\ [$€-407];[Red]\\-#,##0.00\\ [$€-407]"), "#,##0.00 [$€-407];[Red]-#,##0.00 [$€-407]");
        assert_eq!(again("[$CHF-807] 0;-[$$]0"), "[$CHF-807] 0;-[$$]0");
        assert_eq!(again("[$-407]dddd, d. mmmm yyyy"), "[$-407]dddd\", \"d\". \"mmmm yyyy");
    }
}
