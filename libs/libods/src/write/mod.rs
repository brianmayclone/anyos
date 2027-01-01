//! Writing a workbook.
mod cells;
mod chart;
mod condition;
mod extras;
mod pivot;
mod settings;
mod styles;
mod text;
mod workbook;

pub use workbook::{losses, write, Kind};

use crate::{formula::from_excel, names::{NAMES, VERSION}};
use alloc::{format, string::{String, ToString}};
use libopc::xml::Writer;
use libsheet::{formula::{Body, Expr, File}, place::Point, Area, Formula, Grammar, SheetId, Workbook};

/// The shortest text that gives the same number again.
fn number(value: f64) -> String {
    if value != 0.0 && !(1e-6..1e18).contains(&value.abs()) { format!("{value:e}") } else { value.to_string() }
}

/// EMU in points
fn points(emu: u32) -> String {
    format!("{}pt", number(f64::from(emu) / 12_700.0))
}

fn root(name: &str) -> Writer {
    let mut out = Writer::new();
    out.start(name);
    for (short, long) in NAMES {
        out.attr(&format!("xmlns:{short}"), long);
    }
    out.attr("office:version", VERSION);
    out
}

/// The text of `table:formula`.
fn formula(formula: &Formula, book: &Workbook) -> String {
    let text = match &formula.body {
        Body::Raw(text, grammar) if grammar.file == File::Ods => {
            return if text.contains(":=") { text.to_string() } else { format!("of:={text}") };
        }
        Body::Raw(text, _) => text.to_string(),
        Body::Tree(_) => formula.text(book, Grammar::ENGLISH),
    };
    // Other programs show the stored value for a formula of Excel that they do not know.
    from_excel(&text).unwrap_or_else(|| format!("msoxl:={text}"))
}

/// A formula inside a condition, where nothing says which language it has.
fn inner(formula: &Formula, book: &Workbook) -> Option<String> {
    self::formula(formula, book).strip_prefix("of:=").map(String::from)
}

/// `$'My sheet'.A1:.B2`, with `$` in front of every part if it is `fixed`.
fn address(book: &Workbook, sheet: SheetId, area: Area, fixed: bool) -> String {
    let point = |at| Point { at, fixed_row: fixed, fixed_column: fixed };
    let tree = if area.count() == 1 { Expr::Cell(Some(sheet), point(area.first)) } else { Expr::Area(Some(sheet), point(area.first), point(area.last)) };
    let text = inner(&Formula::new(tree), book).unwrap_or_default();
    text.trim_start_matches('[').trim_end_matches(']').into()
}
