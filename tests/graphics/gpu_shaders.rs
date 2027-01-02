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

#[path = "../../apps/forger/src/render/gpu_shaders.rs"]
mod rich;
use rich as gpu_shaders;
#[path = "../../apps/forger/src/render/living_shader.rs"]
mod living;
#[path = "../../apps/forger/src/render/fsr.rs"]
mod fsr;
#[path = "../../apps/forger/src/render/traced_shader.rs"]
mod traced;
#[path = "../../apps/forger/src/render/material.rs"]
mod material;
#[path = "../../apps/forger/src/render/splendour.rs"]
mod splendour;
#[path = "../../apps/forger/src/render/natural.rs"]
mod natural;

/// The effects of strong cards are put into shaders by their text. Where that
/// has changed they would be missing without a word.
#[test]
fn every_effect_of_a_strong_card_fits_its_shader() {
    let [_, layered] = rich::layered();
    let full = material::rich(&rich::furnished(&layered), [4, 116]).unwrap();
    for source in [full.as_str(), &layered, rich::FS_SPRAYS, living::FS_LIVING] {
        let text = splendour::below_clouds(source);
        assert!(text.contains("sunlight = uSunLight * cloudy(vWorld)"));
        assert_eq!(text.matches("uSunLight").count(), 2, "declared once, read once");
        assert_eq!(text.matches("uniform sampler2D uVariation;").count(), 1);
    }
    let small = splendour::small_shadows(rich::FS_OCCLUSION);
    assert!(small.contains("uniform vec4 uToSun;") && small.contains("open *= 1.0 - 0.62 * closely"));
    let soft = splendour::soft_edges(&full);
    assert!(soft.contains("uniform float uSoft;") && soft.contains("turn *= penumbra;"));
    for land in [&full, &traced::shader(&full).unwrap()] {
        let meadows = natural::weathered(&natural::meadows(land));
        assert!(meadows.contains("rough = mix(rough, 0.17, 0.85 * slick);"));
        assert!(meadows.contains("uniform float uField;") && meadows.contains("albedo = mix(albedo, herb"));
    }
    let sheer = splendour::sheer(rich::FS_SPRAYS);
    assert!(sheer.contains("uniform float uSheer;") && sheer.contains("uSunLight * through"));
    let hot = splendour::hot_air(rich::FS_PICTURE);
    assert!(hot.contains("uniform vec2 uHot;") && hot.contains("look += vec2(sin"));
    let deep = splendour::deep_colours(&hot);
    assert_eq!(deep.matches("uDeep").count(), 5);
    let layers = natural::layers(&deep);
    assert!(layers.contains("uniform vec3 uBlue;") && layers.contains("color = mix(color, uBlue"));
    let sky = natural::towering(&forger::FS_SKY.replace(rich::SKY_END, rich::SKY_LINEAR));
    assert!(sky.contains("uniform float uPuffs;") && sky.contains("solid * edge"));
    let crowns = natural::crowns(&sheer);
    assert!(crowns.contains("uniform float uCrown;") && crowns.contains("max(1.0 - inside, 0.2) +"));
}

/// Water is changed four times by its text, and once more for traced light.
#[test]
fn clear_water_fits_every_shader_of_the_water() {
    for source in [forger::FS_WATER, forger::FS_REFLECT, forger::FS_MIRRORED] {
        let clear = natural::clear_water(source);
        assert_eq!(clear.matches("uClear").count(), 4);
        assert_eq!(traced::water(&rich::linear_water(&clear)).is_some(), traced::water(&rich::linear_water(source)).is_some());
    }
}

/// Drivers refuse a second variable of the same name, the compiler of anyOS
/// does not notice.
#[test]
fn no_name_is_declared_twice_in_the_shader_of_the_land() {
    let [_, layered] = rich::layered();
    let full = material::rich(&rich::furnished(&layered), [4, 116]).unwrap();
    let traced = traced::shader(&full).unwrap();
    for land in [rich::FS_TERRAIN, &layered, &full, &traced, &natural::weathered(&natural::meadows(&traced))] {
        let mut names = std::collections::BTreeSet::new();
        for line in land.split("void main()").nth(1).unwrap().lines() {
            let Some(rest) = line.strip_prefix("    ").filter(|l| !l.starts_with(' ')) else { continue };
            let mut words = rest.split([' ', ';']);
            if matches!(words.next(), Some("float" | "vec2" | "vec3" | "vec4")) {
                let name = words.next().unwrap();
                assert!(names.insert(name), "{name} twice");
            }
        }
        assert!(names.len() > 20);
    }
}

/// Without a match `shader` gives nothing and the game has no traced light.
#[test]
fn every_change_for_traced_light_fits_the_shader_of_the_land() {
    let [_, layered] = rich::layered();
    for land in [rich::FS_TERRAIN, &layered] {
        let text = traced::shader(land).expect("a line of the shader has changed");
        for name in ["uTracing.z", "uTraced,", "uTracedLamps,"] {
            assert!(text.contains(name) && !land.contains(name), "{name}");
        }
    }
}

/// TGSI has these operations for one number only, GLSL for vectors too.
#[test]
fn roots_and_powers_of_vectors_keep_all_components() {
    let code = |body: &str| {
        let source = format!("uniform vec3 c; uniform float f; void main() {{ {body} }}");
        let tokens = lexer::tokenize(&source).unwrap();
        let tree = parser::parse(&tokens, types::GL_FRAGMENT_SHADER).unwrap();
        tgsi::compile(&lower::lower(&tree, types::GL_FRAGMENT_SHADER).unwrap(), false, 0, 0)
    };
    for (op, call, one) in [
        ("SQRT", "sqrt(c)", "sqrt(f)"),
        ("RSQ", "inversesqrt(c)", "inversesqrt(f)"),
        ("SIN", "sin(c)", "sin(f)"),
        ("COS", "cos(c)", "cos(f)"),
        ("POW", "pow(c, vec3(2.2))", "pow(f, 2.2)"),
    ] {
        let text = code(&format!("gl_FragColor = vec4({call}, 1.0);"));
        for lane in ["x", "y", "z"] {
            let hit = text.lines().any(|l| {
                l.contains(&format!("{op} ")) && l.contains(&format!("].{lane},"))
                    && l.contains(&format!(".{}", lane.repeat(4)))
            });
            assert!(hit, "{call} lacks {lane}:\n{text}");
        }
        // One number still takes one instruction.
        let text = code(&format!("float r = {one}; gl_FragColor = vec4(r);"));
        assert_eq!(text.matches(&format!("{op} ")).count(), 1, "{one}:\n{text}");
    }
}

/// The high quality picture of Forger fits the same limits.
#[test]
fn rich_programs_translate_and_fit_one_submission() {
    let sky = forger::FS_SKY.replace(rich::SKY_END, rich::SKY_LINEAR);
    let water = rich::linear_water(forger::FS_REFLECT);
    // The water with a mirror image has a place in it for every point.
    let place = |s: &str| s.replace("varying float vBed;\n", "varying float vBed;\nvarying vec3 vPlace;\n").replace("    vSurface = place;\n", "    vSurface = place;\n    vPlace = (uMVP * vec4(place, 1.0)).xyw;\n");
    let mirrored_vs = place(forger::VS_WATER);
    let mirrored = rich::linear_water(&forger::FS_MIRRORED.replace("varying float vBed;\n", "varying float vBed;\nvarying vec3 vPlace;\nuniform sampler2D uMirror;\nuniform vec3 uAcross;\n"));
    assert!(mirrored_vs.contains("vPlace = ") && mirrored.contains("uniform sampler2D uMirror") && mirrored.contains("float glitter"));
    let plain = rich::linear_water(forger::FS_WATER);
    for ripples in [&plain, &mirrored] {
        assert!(ripples.contains("float bend = 2.1 * sin(vWave.x") && ripples.contains("vWave.xy + push"));
    }
    assert!(sky.contains(rich::SKY_LINEAR));
    assert!(water.contains(rich::WATER_LINEAR) && water.contains(rich::WATER_AIR) && plain.contains(rich::WATER_AIR) && plain.contains("float glitter"));
    let [layered_vs, layered_fs] = rich::layered();
    // So has what the materials are like, which only layers have.
    let full = material::rich(&rich::furnished(&layered_fs), [4, 116]).expect("the shader of the land has changed");
    assert!(full.contains("uniform sampler2DArray uStuff;") && !full.contains("DEPTH") && traced::shader(&full).is_some());
    // No puddle below a roof, on snow or on a slope, whatever the map says.
    let line = |name: &str| full.lines().find(|l| l.trim_start().starts_with(name)).unwrap();
    assert!(line("float flatly =").contains("* open * (1.0 - snow) *") && line("float flatly =").contains("n.y * 12.0 - 11.0"));
    assert!(line("float pool =").contains("* flatly *") && line("float pool =").contains("uRain.z"));
    assert!(rich::FS_SPRAYS.contains("* max(n.y, 0.0) * open;"));
    // What a hall needs has its place in both, and goes with traced light.
    for fs in [rich::FS_TERRAIN, &layered_fs[..]] {
        let full = rich::furnished(fs);
        assert!(full.contains(rich::CLOTH) && full.contains(rich::ARMOUR) && traced::shader(&full).is_some());
    }
    assert!(!layered_fs.contains("texture2D(uTexture") && !layered_fs.contains("0.16666667") && layered_vs.contains("vLocal = "));
    assert_eq!(layered_fs.matches("texture2DArray(").count(), 5);
    assert_eq!(layered_fs.matches("vLocal.x").count(), 3);
    // Layers of sandstone are level, so they never depend on the side of a face.
    let strata = layered_fs.lines().find(|l| l.contains("vec2 strata =")).unwrap();
    assert!(strata.contains("- vLocal.y") && !strata.contains("side") && layered_fs.contains("grit = strata;"));
    for (name, vs, fs) in [
        ("layered", &layered_vs[..], &layered_fs[..]),
        ("terrain", rich::VS_TERRAIN, rich::FS_TERRAIN),
        ("sprays", rich::VS_TERRAIN, rich::FS_SPRAYS),
        ("living", living::VS_LIVING, living::FS_LIVING),
        ("boughs", rich::VS_SHADOW, forger::FS_SHADOW),
        ("tint", rich::VS_TINT, rich::FS_TINT),
        ("sky", forger::VS_SKY, &sky),
        ("reflection", forger::VS_WATER, &water),
        ("mirrored", &mirrored_vs, &mirrored),
        ("mirror", forger::VS_MIRROR, forger::FS_MIRROR),
        ("water", forger::VS_WATER, &plain),
        ("occlusion", rich::VS_SCREEN, rich::FS_OCCLUSION),
        ("bright", rich::VS_SCREEN, rich::FS_BRIGHT),
        ("blur", rich::VS_SCREEN, rich::FS_BLUR),
        ("rays", rich::VS_SCREEN, rich::FS_RAYS),
        ("mist", rich::VS_SCREEN, rich::FS_MIST),
        ("beams", rich::VS_SCREEN, rich::FS_BEAMS),
        ("picture", rich::VS_SCREEN, rich::FS_PICTURE),
        ("focus", rich::VS_SCREEN, rich::FS_FOCUS),
        ("smooth", rich::VS_SCREEN, rich::FS_SMOOTH),
        ("gather", rich::VS_SCREEN, rich::FS_GATHER),
        ("moves", rich::VS_SCREEN, rich::FS_MOVES),
        ("sharp", rich::VS_SCREEN, rich::FS_SHARP),
        ("easu", rich::VS_SCREEN, fsr::FS_EASU),
        ("rcas", rich::VS_SCREEN, fsr::FS_RCAS),
        ("shore", rich::VS_SHORE, rich::FS_SHORE),
        ("ice", rich::VS_ICE, rich::FS_ICE),
        ("fall", forger::VS_FALL, forger::FS_FALL),
        ("copy", rich::VS_SCREEN, rich::FS_COPY),
        ("glass", forger::VS_GLASS, forger::FS_GLASS_REFRACT),
    ] {
        let v = vertex(vs);
        let tokens = lexer::tokenize(fs).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let tree = parser::parse(&tokens, types::GL_FRAGMENT_SHADER)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let f = lower::lower(&tree, types::GL_FRAGMENT_SHADER)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let names = |p: &ir::Program| -> Vec<_> {
            p.varyings.iter().map(|v| (v.name.clone(), v.components)).collect()
        };
        assert_eq!(names(&v), names(&f), "{name}");
        let (_, samplers) = tgsi::sampler_uniforms(&f);
        assert!(samplers <= 8, "{name}");
        let code = tgsi::compile(&f, false, samplers as u32, 0);
        if name == "sprays" {
            // An unsupported exp() lowers to zero and hides even nearby leaves in fog.
            assert!(code.contains("POW "), "missing distance falloff on branches");
        }
        let bytes = 32 + 6 * 4 + (code.len() + 1).next_multiple_of(4);
        println!("{name}: {bytes} bytes, {} registers", f.num_regs);
        assert!(bytes <= 64 * 1024, "{name} requires {bytes} bytes");
        assert!((f.num_regs as usize) < ir::MAX_REGS, "{name}");
    }
}

#[path = "../../apps/forger/src/render/shaders.rs"]
mod forger;

#[test]
fn forger_passes_fit_the_interpreter_and_lower_to_tgsi() {
    for (name, vs, fs, texture_reads) in [
        ("terrain", forger::VS_BLOCK, forger::FS_BLOCK, 8),
        ("shadow", forger::VS_SHADOW, forger::FS_SHADOW, 0),
        ("sky", forger::VS_SKY, forger::FS_SKY, 3),
        ("water", forger::VS_WATER, forger::FS_WATER, 0),
        ("reflection", forger::VS_WATER, forger::FS_REFLECT, 26),
        ("glass", forger::VS_GLASS, forger::FS_GLASS, 1),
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

#[test]
fn discard_is_a_fragment_operation() {
    let source = "void main() { if (1.0 > 0.0) discard; }";
    let tree = parser::parse(&lexer::tokenize(source).unwrap(), types::GL_VERTEX_SHADER).unwrap();
    assert!(lower::lower(&tree, types::GL_VERTEX_SHADER).is_err());
    let tree = parser::parse(&lexer::tokenize(source).unwrap(), types::GL_FRAGMENT_SHADER).unwrap();
    let program = lower::lower(&tree, types::GL_FRAGMENT_SHADER).unwrap();
    assert!(program.discards());
    assert!(tgsi::compile(&program, false, 0, 0).contains("KILL_IF"));
}
