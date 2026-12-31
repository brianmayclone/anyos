//! Saves an XLS file as an XLSX file: `cargo run --example xls_convert -- FILE.xls FILE.xlsx`
fn main() {
    let names: Vec<String> = std::env::args().skip(1).collect();
    let read = libxls::read(&std::fs::read(&names[0]).expect("the file")).expect("a workbook");
    let (bytes, losses) = libxlsx::write(&read.book, libxlsx::Kind::Xlsx).expect("a file");
    std::fs::write(&names[1], bytes).expect("a place for the file");
    println!("{:?} {losses:?}", read.losses);
}
