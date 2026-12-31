//! The SPIR-V that libgl makes of the shaders of Forger, for the graphics
//! driver that draws through Vulkan. `SPIRV_VAL` names the validator of
//! SPIRV-Tools; without it only the shape of the modules is checked.
//!
//! rustc --edition 2021 --test tests/graphics/spirv_shaders.rs -o t && SPIRV_VAL=spirv-val ./t
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libgl/src/compiler/ast.rs"]
mod ast;
#[path = "../../libs/libgl/src/compiler/backend_spirv.rs"]
mod backend_spirv;
#[path = "../../libs/libgl/src/compiler/ir.rs"]
mod ir;
#[path = "../../libs/libgl/src/compiler/lexer.rs"]
mod lexer;
#[path = "../../libs/libgl/src/compiler/lower.rs"]
mod lower;
#[path = "../../libs/libgl/src/compiler/parser.rs"]
mod parser;
#[path = "../../libs/libgl/src/types.rs"]
mod types;
#[path = "../../apps/forger/src/render/gpu_shaders.rs"]
mod rich;
#[path = "../../apps/forger/src/render/fsr.rs"]
mod fsr;
#[path = "../../apps/forger/src/render/shaders.rs"]
mod plain;
#[path = "../../apps/forger/src/render/traced_shader.rs"]
mod traced;

use std::io::Write;
use std::process::{Command, Stdio};

fn words(source: &str, stage: u32) -> Vec<u32> {
    let tokens = lexer::tokenize(source).unwrap();
    let tree = parser::parse(&tokens, stage).unwrap();
    backend_spirv::compile(&lower::lower(&tree, stage).unwrap(), stage == types::GL_VERTEX_SHADER)
}

/// The operations of a module, which has to consist of whole ones.
fn operations(module: &[u32]) -> Vec<u32> {
    assert_eq!(module[0], 0x0723_0203);
    let (mut at, mut found) = (5, vec![]);
    while at < module.len() {
        let length = (module[at] >> 16) as usize;
        assert!(length > 0 && at + length <= module.len());
        found.push(module[at] & 0xffff);
        at += length;
    }
    found
}

fn check(name: &str, source: &str, stage: u32) -> Vec<u32> {
    // libgl does not mind these words, other drivers refuse the shader.
    const RESERVED: &str = " asm class union enum typedef template this packed goto switch default inline noinline volatile public static extern external interface long short double half fixed unsigned superp input output sizeof cast namespace using sampler1D sampler3D ";
    let code: String = source.lines().map(|l| l.split("//").next().unwrap()).collect::<Vec<_>>().join("\n");
    for word in code.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty()) {
        assert!(!RESERVED.contains(&format!(" {word} ")), "{name}: `{word}` is reserved");
    }
    let module = words(source, stage);
    let found = operations(&module);
    if let Ok(validator) = std::env::var("SPIRV_VAL") {
        let mut run = Command::new(validator).args(["--target-env", "vulkan1.1"])
            .stdin(Stdio::piped()).stderr(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let bytes: Vec<u8> = module.iter().flat_map(|w| w.to_le_bytes()).collect();
        run.stdin.take().unwrap().write_all(&bytes).unwrap();
        let said = run.wait_with_output().unwrap();
        assert!(said.status.success(), "{name}: {}{}", String::from_utf8_lossy(&said.stdout), String::from_utf8_lossy(&said.stderr));
    }
    found
}

#[test]
fn every_shader_of_forger_is_valid() {
    let [near, land] = rich::layered();
    let lit = traced::shader(&land).unwrap();
    for (name, source) in [
        ("terrain", rich::VS_TERRAIN), ("layered", &near), ("tint", rich::VS_TINT), ("screen", rich::VS_SCREEN),
        ("shore", rich::VS_SHORE), ("ice", rich::VS_ICE), ("block", plain::VS_BLOCK), ("shadow", plain::VS_SHADOW), ("boughs", rich::VS_SHADOW), ("sky", plain::VS_SKY),
        ("glass", plain::VS_GLASS), ("water", plain::VS_WATER), ("mirror", plain::VS_MIRROR), ("fall", plain::VS_FALL), ("smoke", plain::VS_SMOKE),
    ] {
        check(name, source, types::GL_VERTEX_SHADER);
    }
    for (name, source) in [
        ("sprays", rich::FS_SPRAYS),
        ("terrain", rich::FS_TERRAIN), ("layered", &land), ("traced", &lit), ("tint", rich::FS_TINT), ("copy", rich::FS_COPY),
        ("occlusion", rich::FS_OCCLUSION), ("bright", rich::FS_BRIGHT), ("blur", rich::FS_BLUR), ("rays", rich::FS_RAYS),
        ("mist", rich::FS_MIST), ("beams", rich::FS_BEAMS), ("focus", rich::FS_FOCUS), ("picture", rich::FS_PICTURE),
        ("gather", rich::FS_GATHER), ("moves", rich::FS_MOVES), ("sharp", rich::FS_SHARP), ("easu", fsr::FS_EASU), ("rcas", fsr::FS_RCAS), ("smooth", rich::FS_SMOOTH),
        ("shore", rich::FS_SHORE), ("ice", rich::FS_ICE), ("block", plain::FS_BLOCK), ("shadow", plain::FS_SHADOW), ("sky", plain::FS_SKY),
        ("glass", plain::FS_GLASS), ("refract", plain::FS_GLASS_REFRACT), ("water", plain::FS_WATER),
        ("reflect", plain::FS_REFLECT), ("mirror", plain::FS_MIRROR), ("fall", plain::FS_FALL), ("bubble", plain::FS_BUBBLE), ("smoke", plain::FS_SMOKE),
    ] {
        check(name, source, types::GL_FRAGMENT_SHADER);
    }
}

#[test]
fn discarding_blocks_and_every_operation_are_valid() {
    let found = check("discard", "void main() { gl_FragColor = vec4(1.0); discard; gl_FragColor = vec4(0.5); }", types::GL_FRAGMENT_SHADER);
    assert_eq!(found.iter().filter(|o| **o == 252).count(), 1);
    let found = check("cut", "uniform float a; void main() { if (a < 0.5) discard; gl_FragColor = vec4(1.0); }", types::GL_FRAGMENT_SHADER);
    assert!(found.contains(&250) && found.contains(&252));
    let found = check("blocks", "uniform float a; uniform sampler2D t; varying vec2 uv;
        void main() { vec4 c = vec4(0.0); if (a > 0.5) { c = texture2D(t, uv); if (a > 0.8) { c.x = 1.0; } else { c.yz = uv; } }
        gl_FragColor = c; }", types::GL_FRAGMENT_SHADER);
    let count = |op| found.iter().filter(|o| **o == op).count();
    assert!(count(247) >= 2 && count(247) == count(250));
    check("all", "uniform vec4 a; uniform vec4 b; uniform mat4 m; uniform mat3 n; varying vec4 v;
        void main() { vec3 c = cross(a.xyz, b.xyz) + normalize(a.xyz) * length(b.xyz) + reflect(a.xyz, b.xyz);
        vec4 d = min(a, b) + max(a, b) + clamp(a, 0.0, 1.0) + mix(a, b, 0.5) + abs(a) + floor(b) + fract(a);
        d = d + pow(a, b) + sqrt(a) + inversesqrt(b) + sin(a) + cos(b) + m * a + vec4(n * b.xyz, 1.0) - a / b;
        d.xz = c.yx; d.w = float(int(a.x)) + dot(a, b) + dot(a.xyz, c) + dot(a.xy, b.zw);
        gl_FragColor = a.x == b.x ? d : -d * v; }", types::GL_FRAGMENT_SHADER);
}
