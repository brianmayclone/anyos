//! Compile the compositor passes once using the same compiler as libgl.
use gpu_shader_build as shader;

pub fn compile() {
    println!("cargo:rerun-if-changed=src/glass.frag");
    println!("cargo:rerun-if-changed=../../../libs/libgl/src/compiler");
    println!("cargo:rerun-if-changed=../../../libs/libgl/src/types.rs");
    println!("cargo:rerun-if-changed=src/surface.vert");
    println!("cargo:rerun-if-changed=src/surface.frag");
    let program = shader::fragment(include_str!("src/glass.frag"));
    let (slots, count) = shader::sampler_uniforms(&program);
    assert_eq!(count, 2);
    assert_eq!(slots[..2], [Some(3), Some(4)]);
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(path.join("glass.tgsi"), shader::tgsi_fragment(&program, 2)).unwrap();
    // Include typed words so the shader pointer is aligned on both architectures.
    let write = |name: &str, shader: &shader::Program, vertex| {
        let words = shader::spirv(shader, vertex);
        std::fs::write(path.join(name), format!("&{words:?}")).unwrap();
    };
    let vertex = shader::vertex(include_str!("src/surface.vert"));
    write("surface.vert.rs", &vertex, true);
    let surface = shader::fragment(include_str!("src/surface.frag"));
    for (name, mut fragment) in [("surface.frag.rs", surface), ("glass.frag.rs", program)] {
        shader::link(&vertex, &mut fragment);
        write(name, &fragment, false);
    }
}
