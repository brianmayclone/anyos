//! Shows what is read from a file, and saves it as XLSX: `numbers_show FILE [COPY]`

fn main() {
    let mut args = std::env::args().skip(1);
    let file = args.next().expect("numbers_show FILE [COPY]");
    let read = match libnumbers::read(&std::fs::read(file).unwrap()) {
        Ok(read) => read,
        Err(error) => return println!("{error:?}"),
    };
    for sheet in read.book.sheets() {
        println!("== {} {:?} frozen {:?} merged {:?}", sheet.name(), sheet.used(), sheet.frozen, sheet.merged);
        for (row, cells) in sheet.rows() {
            for (column, cell) in cells.cells().iter().filter(|(_, cell)| !cell.is_blank()) {
                println!("{row},{column}: {:?} {}", cell.value, read.book.styles.get(cell.style).format);
            }
        }
    }
    println!("{:?}", read.losses);
    if let Some(copy) = args.next() {
        let (bytes, losses) = libxlsx::write(&read.book, libxlsx::Kind::Xlsx).unwrap();
        println!("written: {losses:?}");
        std::fs::write(copy, bytes).unwrap();
    }
}
