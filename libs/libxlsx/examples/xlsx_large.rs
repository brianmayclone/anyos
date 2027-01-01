//! Time for a large file: `cargo run --release --example xlsx_large -- ROWS`
use libsheet::{Grammar, StyleId, Value, Workbook, At};
use std::time::Instant;

fn main() {
    let rows: u32 = std::env::args().nth(1).and_then(|n| n.parse().ok()).unwrap_or(50_000);
    let mut book = Workbook::new();
    let id = book.add_sheet("Large").unwrap();
    for row in 0..rows {
        for column in 0..8 {
            book.load_value(id, At::new(row, column), Value::Number(f64::from(row) * 1.25 + f64::from(column)), StyleId(0));
        }
        book.load_value(id, At::new(row, 8), Value::text(&format!("Row {row}")), StyleId(0));
        book.load_formula(id, At::new(row, 9), &format!("SUM(A{0}:H{0})", row + 1), Grammar::XLSX, Value::Number(0.0), StyleId(0));
    }
    book.loaded(true);
    let start = Instant::now();
    let (bytes, _) = libxlsx::write(&book, libxlsx::Kind::Xlsx).unwrap();
    println!("xlsx: written in {:?}, {} bytes", start.elapsed(), bytes.len());
    let start = Instant::now();
    libxlsx::read(&bytes).unwrap();
    println!("xlsx: read in {:?}", start.elapsed());
}
