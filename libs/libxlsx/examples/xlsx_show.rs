//! Prints what was read: `cargo run --example xlsx_show -- FILE`
fn main() {
    let bytes = std::fs::read(std::env::args().nth(1).expect("a name")).expect("the file");
    let read = libxlsx::read(&bytes).expect("a workbook");
    for style in read.book.styles.all() {
        println!("{style:?}");
    }
    for sheet in read.book.sheets() {
        println!("== {} {:?}", sheet.name(), sheet.used());
        for (row, cells) in sheet.rows() {
            for (column, cell) in cells.cells() {
                println!("{} {:?}", libsheet::At::new(row, *column), cell);
            }
        }
        println!("{:?}\n{:?}\n{:?}", sheet.rules, sheet.validations, sheet.runs);
        println!("{:?}", sheet.kept.iter().map(|k| &k.name).collect::<Vec<_>>());
    }
}
