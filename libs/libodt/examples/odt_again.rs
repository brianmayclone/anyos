//! Reads a file, says what is in it and writes it once more:
//! `cargo run -p libodt --example odt_again -- FILE COPY [new]`, "new" forgets the old file.
use libdocument::Block;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let start = std::time::Instant::now();
    let (document, origin) = libodt::read(&std::fs::read(&args[0]).unwrap()).unwrap();
    let tables = document.body.iter().filter(|b| matches!(b, Block::Table(_))).count();
    println!("{} blocks, {tables} tables, {} styles, {} pictures, lost: {:?}", document.body.len(), document.styles.list.len(),
        document.media.len(), document.losses);
    println!("read in {:?}", start.elapsed());
    let origin = Some(&origin).filter(|_| args.get(2).is_none());
    std::fs::write(&args[1], libodt::write(&document, origin).unwrap()).unwrap();
}
