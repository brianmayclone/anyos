//! Prints everything that was read: `cargo run --example xls_show -- FILE.xls` (or an XLSX file, to compare)
fn main() {
    let bytes = std::fs::read(std::env::args().nth(1).expect("a name")).expect("the file");
    let (book, losses) = if bytes.starts_with(b"PK") {
        let read = libxlsx::read(&bytes).expect("a workbook");
        (read.book, read.losses)
    } else {
        let read = libxls::read(&bytes).expect("a workbook");
        (read.book, read.losses)
    };
    println!("{:?} {} {}", book.styles.get(libsheet::StyleId(0)), book.from_1904, book.active);
    for sheet in book.sheets() {
        println!("== {} {:?} hidden {} {}", sheet.name(), sheet.used(), sheet.hidden, sheet.very_hidden);
        for (number, row) in sheet.rows() {
            println!("row {number} {:?} {} {} {:?}", row.height, row.hidden, row.level, row.style.map(|id| book.styles.get(id)));
            for (column, cell) in row.cells() {
                println!("{} {:?}", libsheet::At::new(number, *column), book.styles.get(cell.style));
            }
        }
        println!("columns {:?} {:?} usual {} {}", sheet.columns, sheet.rest, sheet.usual_width, sheet.usual_height);
        println!("frozen {:?} tab {:?} grid {} zoom {} rtl {} protected {}", sheet.frozen, sheet.tab, sheet.grid, sheet.zoom, sheet.right_to_left, sheet.protected);
        println!("merged {:?}\nfilter {:?}\nnotes {:?}\nlinks {:?}\nruns {:?}\n{:#?}", sheet.merged, sheet.filter, sheet.notes, sheet.links, sheet.runs, sheet.paper);
        println!("{:#?}\n{:#?}", sheet.rules, sheet.validations);
        println!("{:?}", sheet.kept.iter().map(|kept| &kept.name).collect::<Vec<_>>());
    }
    println!("{losses:?}");
}
