//! Writes the file of the tests: `cargo run -p libodt --example odt_sample -- FILE`
#[allow(dead_code)]
#[path = "../tests/sample/mod.rs"]
mod sample;

fn main() {
    std::fs::write(std::env::args().nth(1).unwrap(), sample::file(&sample::body())).unwrap();
}
