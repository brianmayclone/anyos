//! Reads a workbook and writes it again: `cargo run --example xlsx_copy -- IN OUT`
fn main() {
    let names: Vec<String> = std::env::args().skip(1).collect();
    let bytes = std::fs::read(&names[0]).expect("the file");
    let read = libxlsx::read(&bytes).expect("a workbook");
    let kind = match names[1].rsplit('.').next() {
        Some("xlsm") => libxlsx::Kind::Xlsm,
        Some("xltx") => libxlsx::Kind::Xltx,
        _ => libxlsx::Kind::Xlsx,
    };
    println!("read: {:?}, template {}, macros {}", read.losses, read.template, read.macros);
    let (out, losses) = libxlsx::write(&read.book, kind).expect("a file");
    println!("written: {losses:?}");
    std::fs::write(&names[1], out).expect("written");
}
