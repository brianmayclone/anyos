//! Reads a workbook and writes it again: `cargo run --example ods_copy -- IN OUT`
fn main() {
    let names: Vec<String> = std::env::args().skip(1).collect();
    let bytes = std::fs::read(&names[0]).expect("the file");
    let read = libods::read(&bytes).expect("a workbook");
    let kind = match names[1].rsplit('.').next() {
        Some("ots") => libods::Kind::Ots,
        _ => libods::Kind::Ods,
    };
    println!("read: {:?}, template {}, macros {}", read.losses, read.template, read.macros);
    let (out, losses) = libods::write(&read.book, kind).expect("a file");
    println!("written: {losses:?}");
    std::fs::write(&names[1], out).expect("written");
}
