//! Exercise the actual GLSL parser, lowering pass and TGSI text emitter.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libgl/src/compiler/ast.rs"]
mod ast;
#[path = "../../libs/libgl/src/compiler/ir.rs"]
mod ir;
#[path = "../../libs/libgl/src/compiler/lexer.rs"]
mod lexer;
#[path = "../../libs/libgl/src/compiler/lower.rs"]
mod lower;
#[path = "../../libs/libgl/src/compiler/parser.rs"]
mod parser;
#[path = "../../libs/libgl/src/compiler/backend_tgsi.rs"]
mod tgsi;
#[path = "../../libs/libgl/src/types.rs"]
mod types;

fn vertex(src: &str) -> ir::Program {
    let tokens = lexer::tokenize(src).unwrap();
    let ast = parser::parse(&tokens, types::GL_VERTEX_SHADER).unwrap();
    lower::lower(&ast, types::GL_VERTEX_SHADER).unwrap()
}

#[test]
fn single_component_selection_broadcasts_for_vector_arithmetic() {
    let prog = vertex(
        "attribute vec4 inputPos; void main() {
        gl_Position = inputPos * inputPos.y; }",
    );
    let text = tgsi::compile(&prog, true, 0, 0);
    assert!(text.contains(".yyyy"), "{text}");
    assert!(!text.contains(".yxxx"), "{text}");
}

#[test]
fn fog_distance_uses_position_before_subsequent_assignment() {
    use ir::Inst::*;
    let prog = vertex(
        "attribute vec4 inputPos; varying float fog;
        void main() { vec4 p = inputPos; gl_Position = p; p = vec4(0.0);
            fog = gl_Position.w; }",
    );
    let position = prog
        .instructions
        .iter()
        .find_map(|op| match op {
            StorePosition(reg) => Some(*reg),
            _ => None,
        })
        .unwrap();
    assert!(prog
        .instructions
        .iter()
        .any(|op| matches!(op, Swizzle(_, reg, [3, ..], 1) if *reg == position)));
    let text = tgsi::compile(&prog, true, 0, 0);
    assert!(text.contains(&format!("TEMP[{position}].wwww")), "{text}");
}

#[test]
fn repeated_samples_stay_in_unit_zero() {
    let source = "uniform sampler2D albedo; varying vec2 uv;
        void main() { gl_FragColor = texture2D(albedo, uv) + texture2D(albedo, uv); }";
    let tokens = lexer::tokenize(source).unwrap();
    let ast = parser::parse(&tokens, types::GL_FRAGMENT_SHADER).unwrap();
    let shader = lower::lower(&ast, types::GL_FRAGMENT_SHADER).unwrap();
    let text = tgsi::compile(&shader, false, 1, 0);
    assert_eq!(text.matches("SAMP[0], 2D").count(), 2, "{text}");
    assert!(!text.contains("SAMP[1]"));
}

#[test]
fn samplers_follow_linked_uniform_slots_independently_of_names() {
    let src = "uniform mat4 light; uniform sampler2D diffuse;
        uniform sampler2D z; varying vec2 uv;
        void main() { gl_FragColor = texture2D(z, uv)
            + texture2D(diffuse, uv) + texture2D(z, uv); }";
    let tokens = lexer::tokenize(src).unwrap();
    let ast = parser::parse(&tokens, types::GL_FRAGMENT_SHADER).unwrap();
    let mut shader = lower::lower(&ast, types::GL_FRAGMENT_SHADER).unwrap();
    for op in &mut shader.instructions {
        if let ir::Inst::LoadUniform(_, slot) = op {
            *slot += 3;
        }
    }
    let (uniforms, count) = tgsi::sampler_uniforms(&shader);
    assert_eq!(&uniforms[..count], &[Some(8), Some(7)]);
    let text = tgsi::compile(&shader, false, 3, 0);
    assert_eq!(text.matches("SAMP[0], 2D").count(), 2);
    assert_eq!(text.matches("SAMP[1], 2D").count(), 1);
    assert!(!text.contains("SAMP[2]"));
}

#[path = "../../apps/forger/src/render/shaders.rs"]
mod forger;

#[test]
fn forger_passes_fit_the_interpreter_and_lower_to_tgsi() {
    for (name, vs, fs, texture_reads) in [
        ("terrain", forger::VS_BLOCK, forger::FS_BLOCK, 8),
        ("shadow", forger::VS_SHADOW, forger::FS_SHADOW, 0),
        ("sky", forger::VS_SKY, forger::FS_SKY, 1),
        ("water", forger::VS_WATER, forger::FS_WATER, 0),
        ("reflection", forger::VS_WATER, forger::FS_REFLECT, 26),
    ] {
        let v = vertex(vs);
        let tokens = lexer::tokenize(fs).unwrap();
        let tree = parser::parse(&tokens, types::GL_FRAGMENT_SHADER).unwrap();
        let f = lower::lower(&tree, types::GL_FRAGMENT_SHADER).unwrap();
        assert_eq!(v.varyings.len(), f.varyings.len(), "{name}");
        for (src, dst) in v.varyings.iter().zip(&f.varyings) {
            assert_eq!(src.name, dst.name, "{name}");
            assert_eq!(src.components, dst.components, "{name}");
        }
        let (_, samplers) = tgsi::sampler_uniforms(&f);
        let code = tgsi::compile(&f, false, samplers as u32, 0);
        assert_eq!(code.matches("TEX ").count(), texture_reads, "{name}");
        // VirtIO Submit3D reserves 32 bytes and the VirGL shader header
        // another six words. Include a terminating NUL and word padding.
        let bytes = 32 + 6 * 4 + (code.len() + 1).next_multiple_of(4);
        assert!(bytes <= 64 * 1024, "{name} requires {bytes} bytes");
        if name == "reflection" {
            assert_eq!(samplers, 3);
            assert_eq!(code.matches("SAMP[0], 2D").count(), 1);
            assert_eq!(code.matches("SAMP[1], 2D").count(), 24);
            assert_eq!(code.matches("SAMP[2], 2D").count(), 1);
        }
        assert!(tgsi::compile(&v, true, 0, 0).contains("OUT[0]"), "{name}");
    }
}

#[test]
fn guarded_precision_aliases() {
    let source = "
        #ifdef GL_ES
        #define COLOR_QUALIFIER lowp
        precision mediump float;
        #else
        #define COLOR_QUALIFIER
        #error inactive
        #endif
        varying COLOR_QUALIFIER vec4 tint;
        void main() { gl_FragColor = tint; }";
    let tokens = lexer::tokenize(source).unwrap();
    let tree = parser::parse(&tokens, types::GL_FRAGMENT_SHADER).unwrap();
    let program = lower::lower(&tree, types::GL_FRAGMENT_SHADER).unwrap();
    assert_eq!(program.varyings[0].name, "tint");
    assert_eq!(program.varyings[0].components, 4);
    let nested = "#ifndef GL_ES\n#ifdef GL_ES\nbad\n#else\nbad\n#endif\n#else\nhighp\n#endif";
    assert_eq!(lexer::tokenize(nested).unwrap(), [lexer::Token::HighP]);
    for invalid in ["#else", "#endif", "#ifdef X", "#ifdef X\n#else\n#else\n#endif"] {
        assert!(lexer::tokenize(invalid).is_err());
    }
}
