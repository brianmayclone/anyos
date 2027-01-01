//! Compile the compositor passes once using the same compiler as libgl.
use gpu_shader_build as shader;

pub fn compile() {
    println!("cargo:rerun-if-changed=src/glass.frag");
    println!("cargo:rerun-if-changed=../../../libs/libgl/src/compiler");
    println!("cargo:rerun-if-changed=../../../libs/libgl/src/types.rs");
    println!("cargo:rerun-if-changed=src/surface.vert");
    println!("cargo:rerun-if-changed=src/surface.frag");
    for file in ["box", "halve", "expand"] {
        println!("cargo:rerun-if-changed=src/{file}.frag");
    }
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
    let fragment = |name: &str, mut fragment: shader::Program| {
        shader::link(&vertex, &mut fragment);
        write(name, &fragment, false);
    };
    fragment("surface.frag.rs", surface);
    fragment("glass.frag.rs", program);
    fragment(
        "halve.frag.rs",
        shader::fragment(include_str!("src/halve.frag")),
    );
    fragment(
        "expand.frag.rs",
        shader::fragment(include_str!("src/expand.frag")),
    );
    // The shared compiler does not yet lower dynamic loops. Specialize the
    // maximum tap count so common small lenses avoid the large kernel.
    for taps in [8, 18, 32] {
        let pairs = (1..=taps).map(|i| format!(
            "total = total + (texture2D(image, uv - delta * {i}.0).rgb + texture2D(image, uv + delta * {i}.0).rgb) * clamp(radius - {}.0, 0.0, 1.0);\n", i - 1
        )).collect::<String>();
        let source = include_str!("src/box.frag").replace("// PAIRS", &pairs);
        fragment(&format!("box{taps}.frag.rs"), shader::fragment(&source));
    }
}
