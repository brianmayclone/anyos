//! Writes the file of the tests: `cargo run -p libdocx --example sample -- FILE`
#[allow(dead_code)]
#[path = "../tests/sample/mod.rs"]
mod sample;

fn main() {
    std::fs::write(std::env::args().nth(1).unwrap(), sample::file(&sample::body(), false)).unwrap();
}
