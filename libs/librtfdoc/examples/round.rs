//! Reads an RTF file as a document with pages and writes it again:
//! `cargo run -p librtfdoc --example round -- IN OUT`. Prints what is lost.
fn main() {
    let mut names = std::env::args().skip(1);
    let (Some(from), Some(to)) = (names.next(), names.next()) else { panic!("IN OUT") };
    let (document, origin) = librtfdoc::read(&std::fs::read(from).unwrap()).unwrap_or_else(|e| panic!("{e:?}"));
    println!("blocks {} stories {} styles {} losses {:?}", document.body.len(), document.stories.len(), document.styles.list.len(), librtfdoc::losses(&document));
    std::fs::write(to, librtfdoc::write(&document, Some(&origin))).unwrap();
}
