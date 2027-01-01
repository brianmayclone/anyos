//! Prints values and formulas: `cargo run --example xls_cells -- FILE.xls` (or an XLSX file, to compare)
use libsheet::Grammar;

fn main() {
    let bytes = std::fs::read(std::env::args().nth(1).expect("a name")).expect("the file");
    let (book, losses) = if bytes.starts_with(b"PK") {
        let read = libxlsx::read(&bytes).expect("a workbook");
        (read.book, read.losses)
    } else {
        let read = libxls::read(&bytes).expect("a workbook");
        (read.book, read.losses)
    };
    for name in &book.names {
        println!("{} {:?} {}", name.name, name.sheet, name.formula.text(&book, Grammar::XLSX));
    }
    for sheet in book.sheets() {
        println!("== {} {:?}", sheet.name(), sheet.used());
        for (row, cells) in sheet.rows() {
            for (column, cell) in cells.cells() {
                let formula = cell.formula.as_ref().map(|formula| formula.text(&book, Grammar::XLSX));
                println!("{} {:?} {}", libsheet::At::new(row, *column), cell.value, formula.unwrap_or_default());
            }
        }
    }
    eprintln!("{losses:?}");
}
