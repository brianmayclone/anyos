//! Prints the intermediate code of one source file: cargo run --bin mir FILE
fn main() {
    let file = std::env::args().nth(1).expect("file");
    let source = std::fs::read_to_string(&file).unwrap();
    let opts = anyrc::driver::CompileOptions {
        input: file.clone(),
        crate_name: Some("probe".into()),
        crate_type: anyrc::driver::CrateType::Lib,
        emit: anyrc::driver::EmitKind::Mir,
        ..Default::default()
    };
    match anyrc::driver::compile(&source, &file, &opts) {
        Ok(text) => print!("{}", String::from_utf8_lossy(&text)),
        Err(errors) => errors.iter().for_each(|e| eprintln!("{}", e.message)),
    }
}
