//! Host build interface for the shader compiler shared with libgl.
#![no_std]
#![allow(dead_code)]
extern crate alloc;
#[path = "compiler/ast.rs"]
mod ast;
#[path = "compiler/ir.rs"]
mod ir;
#[path = "compiler/lexer.rs"]
mod lexer;
#[path = "compiler/lower.rs"]
mod lower;
#[path = "compiler/parser.rs"]
mod parser;
#[path = "compiler/backend_spirv.rs"]
mod spirv;
#[path = "compiler/backend_tgsi.rs"]
mod tgsi;
#[path = "types.rs"]
mod types;

pub use ir::Program;
pub use spirv::compile as spirv;
pub use tgsi::sampler_uniforms;

pub fn vertex(source: &str) -> Program {
    parse(source, types::GL_VERTEX_SHADER)
}

pub fn fragment(source: &str) -> Program {
    parse(source, types::GL_FRAGMENT_SHADER)
}

fn parse(source: &str, stage: u32) -> Program {
    let tokens = lexer::tokenize(source).expect("shader lexer");
    let ast = parser::parse(&tokens, stage).expect("shader parser");
    lower::lower(&ast, stage).expect("shader IR")
}

pub fn link(vertex: &Program, fragment: &mut Program) {
    assert!(ir::link_varyings(vertex, fragment, 8));
    assert!(ir::link_fragment_uniforms(vertex, fragment, 128));
}

pub fn tgsi_fragment(fragment: &Program, samplers: u32) -> alloc::string::String {
    tgsi::compile(fragment, false, samplers, 0)
}
