//! Compiles a file to an object file: obj FILE.rs FILE.o
use anyrc::driver::{compile, CompileOptions, CrateType, EmitKind};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let opts = CompileOptions {
        input: args[1].clone(),
        crate_name: Some("probe".into()),
        crate_type: CrateType::Lib,
        emit: EmitKind::Obj,
        ..Default::default()
    };
    let source = std::fs::read_to_string(&args[1]).unwrap();
    match compile(&source, &args[1], &opts) {
        Ok(object) => std::fs::write(&args[2], object).unwrap(),
        Err(errors) => { for error in errors { eprintln!("error: {}", error.message) } std::process::exit(1) }
    }
}
