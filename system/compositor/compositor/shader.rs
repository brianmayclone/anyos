//! Compile the compositor glass pass once using the same compiler as libgl.
#![allow(dead_code)]
#[path = "../../../libs/libgl/src/compiler/ast.rs"]
mod ast;
#[path = "../../../libs/libgl/src/compiler/ir.rs"]
mod ir;
#[path = "../../../libs/libgl/src/compiler/lexer.rs"]
mod lexer;
#[path = "../../../libs/libgl/src/compiler/lower.rs"]
mod lower;
#[path = "../../../libs/libgl/src/compiler/parser.rs"]
mod parser;
#[path = "../../../libs/libgl/src/compiler/backend_tgsi.rs"]
mod tgsi;
#[path = "../../../libs/libgl/src/types.rs"]
pub mod types;

pub fn compile() {
    println!("cargo:rerun-if-changed=src/glass.frag");
    println!("cargo:rerun-if-changed=../../../libs/libgl/src/compiler");
    println!("cargo:rerun-if-changed=../../../libs/libgl/src/types.rs");
    let source = include_str!("src/glass.frag");
    let tokens = lexer::tokenize(source).expect("glass lexer");
    let ast = parser::parse(&tokens, types::GL_FRAGMENT_SHADER).expect("glass parser");
    let program = lower::lower(&ast, types::GL_FRAGMENT_SHADER).expect("glass IR");
    let (slots, count) = tgsi::sampler_uniforms(&program);
    assert_eq!(count, 2);
    assert_eq!(slots[..2], [Some(3), Some(4)]);
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(path.join("glass.tgsi"), tgsi::compile(&program, false, 2, 0)).unwrap();
}
