//! Reads an RTF file and writes it again: `cargo run --example round -- IN OUT`.
//! Prints what the writer cannot keep.
fn main() {
    let mut names = std::env::args().skip(1);
    let (Some(from), Some(to)) = (names.next(), names.next()) else { panic!("IN OUT") };
    let document = librtf::read(&std::fs::read(from).unwrap()).unwrap_or_else(|e| panic!("{e:?}"));
    println!("losses {} paragraphs {} rows {}", document.losses.0, document.paragraphs.len(), document.rows.len());
    std::fs::write(to, librtf::write(&document)).unwrap();
}
