//! Exercise the actual GLSL parser, lowering pass and TGSI text emitter.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libgl/src/compiler/ast.rs"]
mod ast;
#[path = "../../libs/libgl/src/compiler/backend_sw.rs"]
mod backend_sw;
#[path = "../../libs/libgl/src/compiler/ir.rs"]
mod ir;
#[path = "../../libs/libgl/src/compiler/lexer.rs"]
mod lexer;
#[path = "../../libs/libgl/src/compiler/lower.rs"]
mod lower;
#[path = "../../libs/libgl/src/rasterizer/math.rs"]
pub mod gl_math;
#[path = "../../libs/libforger/src/math.rs"]
mod forger_math;
/// libgl and Forger both call theirs `math`.
pub mod math {
    pub use crate::forger_math::{add, cell, floor, length, normalize, scale, sin_cos, V3};
    pub use crate::gl_math::*;
}
#[path = "../../libs/libgl/src/compiler/parser.rs"]
mod parser;
#[path = "../../libs/libgl/src/simd.rs"]
mod simd;
#[path = "../../libs/libgl/src/compiler/backend_tgsi.rs"]
mod tgsi;
#[path = "../../libs/libgl/src/types.rs"]
mod types;
mod rasterizer {
    pub const MAX_VARYINGS: usize = 8;
    pub use super::gl_math as math;
}
use types::{GL_FRAGMENT_SHADER, GL_VERTEX_SHADER};

#[path = "../../apps/forger/src/render/shaders.rs"]
mod forger;

fn compile(source: &str, stage: u32) -> Result<ir::Program, String> {
    let tokens = lexer::tokenize(source).unwrap();
    let ast = parser::parse(&tokens, stage).unwrap();
    lower::lower(&ast, stage)
}

fn pixel(p: &ir::Program, uniforms: &[[f32; 4]]) -> [f32; 4] {
    let mut exec = backend_sw::ShaderExec::new(p.num_regs, 0);
    exec.execute(p, &[], uniforms, None, |_, _, _| [1.0; 4]);
    exec.frag_color
}

/// `v.xz = pair` puts the second part into z, whatever stands in between.
#[test]
fn assigned_lanes_take_their_own_part_of_the_value() {
    let run = |body: &str| pixel(&compile(&format!("uniform vec4 a; uniform float on; void main(){{ vec4 v = vec4(1.0, 2.0, 3.0, 4.0); {body} gl_FragColor = v; }}"), GL_FRAGMENT_SHADER).unwrap(), &[[10., 20., 30., 40.], [1.; 4]]);
    assert_eq!(run("v.xz = a.xy;"), [10., 2., 20., 4.]);
    assert_eq!(run("v.xz += a.xy * 2.0;"), [21., 2., 43., 4.]);
    assert_eq!(run("v.zx = a.xy;"), [20., 2., 10., 4.]);
    assert_eq!(run("v.yzw = a.xyz;"), [1., 10., 20., 30.]);
    assert_eq!(run("v.xy = a.zw;"), [30., 40., 3., 4.]);
    assert_eq!(run("v.w = a.y;"), [1., 2., 3., 20.]);
    assert_eq!(run("v.yw += 1.0;"), [1., 3., 3., 5.]);
    assert_eq!(run("if (on > 0.5) { v.xz -= a.xy; }"), [-9., 2., -17., 4.]);
}

/// Two components have to stay two, whatever the rest of the register holds.
#[test]
fn products_and_lengths_use_as_many_components_as_the_value_has() {
    let p = compile(
        "uniform vec4 a; uniform vec2 zero; void main(){
            vec2 cell = floor(a.xy / zero);
            float d = dot(a.xy, vec2(2.0, 1.0));
            vec2 n = normalize(a.xy);
            gl_FragColor = vec4(length(a.xy), d, n.y, dot(a, a)); }",
        GL_FRAGMENT_SHADER,
    )
    .unwrap();
    let got = pixel(&p, &[[3.0, 4.0, f32::NAN, 9.0], [1.0, 1.0, 0.0, 0.0]]);
    assert_eq!(&got[..2], &[5.0, 10.0]);
    assert!((got[2] - 0.8).abs() < 0.01 && got[3].is_nan(), "{got:?}");
    let got = pixel(&p, &[[1.0, 2.0, 3.0, 4.0], [1.0, 1.0, 0.0, 0.0]]);
    assert_eq!(got[3], 30.0);
    let text = tgsi::compile(&p, false, 0, 0);
    assert!(!text.contains("DP3") && text.contains("DP4"), "{text}");
}

#[test]
fn vector_division_uses_each_lane_in_the_interpreter_and_tgsi() {
    let p = compile(
        "uniform vec4 a; uniform vec4 b; void main(){gl_FragColor=a/b;}",
        GL_FRAGMENT_SHADER,
    )
    .unwrap();
    assert_eq!(
        pixel(&p, &[[1., 1., 1., 1.], [1., 2., -4., 8.]]),
        [1., 0.5, -0.25, 0.125]
    );
    let (dst, a, b) = p
        .instructions
        .iter()
        .find_map(|op| match op {
            ir::Inst::Div(d, a, b) => Some((*d, *a, *b)),
            _ => None,
        })
        .unwrap();
    let code = tgsi::compile(&p, false, 0, 0);
    for lane in ["x", "y", "z", "w"] {
        let swizzle = lane.repeat(4);
        let expected = format!("RCP TEMP[{dst}].{lane}, TEMP[{b}].{swizzle}");
        assert!(code.contains(&expected), "missing {expected} in {code}");
    }
    assert!(code.contains(&format!("MUL TEMP[{dst}], TEMP[{a}], TEMP[{dst}]")));
}

#[test]
fn nested_branches_preserve_outputs_and_freeze_condition() {
    let p = compile(
        "uniform float a;uniform float b;
        void main(){
            float flag=a;
            vec4 value=vec4(0.0);
            if (flag>0.0) {
                flag=0.0;
                value.x=1.0;
                if (b>0.0) {value.y=2.0;} else {value.z=3.0;}
            } else {value.w=4.0;}
            gl_FragColor=value;
            if (flag<0.0) {gl_FragColor=vec4(8.0);}
        }",
        GL_FRAGMENT_SHADER,
    )
    .unwrap();
    assert_eq!(pixel(&p, &[[1.0; 4], [1.0; 4]]), [1.0, 2.0, 0.0, 0.0]);
    assert_eq!(pixel(&p, &[[1.0; 4], [0.0; 4]]), [1.0, 0.0, 3.0, 0.0]);
    assert_eq!(pixel(&p, &[[0.0; 4], [1.0; 4]]), [0.0, 0.0, 0.0, 4.0]);
    assert_eq!(pixel(&p, &[[-1.0; 4], [0.0; 4]]), [8.0; 4]);
    let code = tgsi::compile(&p, false, 0, 0);
    // Guarded assignments can use MOV. Verify actual control flow, including
    // both else arms, so expensive branches do not execute unconditionally.
    assert_eq!(code.matches(": IF ").count(), 5);
    assert_eq!(code.matches(": ENDIF").count(), 5);
    let mut depth = 0;
    let mut deepest = 0;
    for line in code.lines() {
        if line.contains(": IF ") {
            depth += 1;
            deepest = deepest.max(depth);
        } else if line.contains(": ENDIF") {
            depth -= 1;
            assert!(depth >= 0);
        }
    }
    assert_eq!((deepest, depth), (2, 0));
}

#[test]
fn linked_uniforms_share_slots_across_stages_and_keep_matrix_columns() {
    let vs = compile(
        "uniform mat4 view;uniform vec4 tint;void main(){gl_Position=tint;}",
        GL_VERTEX_SHADER,
    )
    .unwrap();
    let mut fs = compile(
        "uniform vec4 tint;uniform mat4 view;uniform vec4 light;
        void main(){gl_FragColor=view*tint+light;}",
        GL_FRAGMENT_SHADER,
    )
    .unwrap();
    assert!(!ir::link_fragment_uniforms(&vs, &mut fs, 5));
    assert!(ir::link_fragment_uniforms(&vs, &mut fs, 6));
    let slots = fs
        .instructions
        .iter()
        .filter_map(|op| {
            if let ir::Inst::LoadUniform(_, slot) = op {
                Some(*slot)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(slots, [4, 0, 1, 2, 3, 5]);
    assert_eq!(
        pixel(
            &fs,
            &[
                [1., 0., 0., 0.],
                [0., 2., 0., 0.],
                [0., 0., 3., 0.],
                [0., 0., 0., 4.],
                [1., 2., 3., 4.],
                [1.; 4]
            ]
        ),
        [2., 5., 10., 17.]
    );
    let mut mismatch = compile(
        "uniform float tint;void main(){gl_FragColor=vec4(tint);}",
        GL_FRAGMENT_SHADER,
    )
    .unwrap();
    assert!(!ir::link_fragment_uniforms(&vs, &mut mismatch, 6));
}

fn demo(name: &str, stage: u32) -> ir::Program {
    let src = include_str!("../../apps/gldemo/src/main.rs");
    let prefix = format!("static {name}: &str = \"");
    let shader = src
        .split_once(&prefix)
        .unwrap()
        .1
        .split_once("\";")
        .unwrap()
        .0;
    compile(shader, stage).unwrap()
}

#[test]
fn gl_demo_uses_valid_ir_and_two_samplers() {
    for (v, f, expected) in [
        ("VS_SOURCE", "FS_SOURCE", 2),
        ("SHADOW_VS_SOURCE", "SHADOW_FS_SOURCE", 0),
    ] {
        let vs = demo(v, GL_VERTEX_SHADER);
        let mut fs = demo(f, GL_FRAGMENT_SHADER);
        assert!(ir::link_fragment_uniforms(&vs, &mut fs, 128));
        let (_, num) = tgsi::sampler_uniforms(&fs);
        assert_eq!(num, expected);
        eprintln!(
            "{f} consumes {} registers and {} operations",
            fs.num_regs,
            fs.instructions.len()
        );
        let code = tgsi::compile(&fs, false, num as u32, 0);
        assert!(code.contains("OUT[0]"));
    }
}

#[test]
fn many_statements_reuse_scratch_but_retain_live_values_and_nested_guards() {
    let source = format!(
        "uniform float mode; void main(){{ float f=0.0; float keep=mode+1.0;
         if (mode>0.0) {{ if (keep>2.0) {{ {} }} else {{ f=keep; }} }}
         else {{ f=keep+2.0; }} gl_FragColor=vec4(f,keep,f+keep,1.0); }}",
        "f+=max(keep-2.0,0.0);".repeat(ir::MAX_REGS)
    );
    let shader = compile(&source, GL_FRAGMENT_SHADER).unwrap();
    assert!(shader.num_regs < 40);
    let sum = ir::MAX_REGS as f32;
    assert_eq!(pixel(&shader, &[[2.; 4]]), [sum, 3., sum + 3., 1.]);
    assert_eq!(pixel(&shader, &[[1.; 4]]), [2., 2., 4., 1.]);
    assert_eq!(pixel(&shader, &[[0.; 4]]), [3., 1., 4., 1.]);
}

#[test]
fn oversize_live_register_sets_fail_before_execution() {
    let mut source = String::from("void main(){float v0=0.0;");
    for i in 1..ir::MAX_REGS {
        source.push_str(&format!("float v{i}=v{}+1.0;", i - 1));
    }
    source.push_str("gl_FragColor=vec4(v0);}");
    assert!(compile(&source, GL_FRAGMENT_SHADER).is_err());
}

#[test]
fn skipped_arms_never_sample_and_preserve_shared_literals() {
    fn unreachable_texture(_: u32, _: f32, _: f32) -> [f32; 4] {
        panic!("sampled a disabled texture");
    }
    let p = compile(
        "uniform sampler2D depthTex; uniform float enabled;
        void main(){vec4 c=vec4(0.0);
            if(enabled>0.0){
                c=texture2D(depthTex,vec2(0.125));
                if(enabled>1.0){c+=vec4(0.25);}
            }
            gl_FragColor=c+vec4(0.125);}",
        GL_FRAGMENT_SHADER,
    )
    .unwrap();
    let mut exec = backend_sw::ShaderExec::new(p.num_regs, 0);
    exec.execute(&p, &[], &[[0.; 4], [0.; 4]], None, unreachable_texture);
    assert_eq!(exec.frag_color, [0.125; 4]);
    assert_eq!(pixel(&p, &[[0.; 4], [1.; 4]]), [1.125; 4]);
    assert_eq!(pixel(&p, &[[0.; 4], [2.; 4]]), [1.375; 4]);
}

#[test]
fn mat3_columns_share_the_same_layout_as_sampler_slots() {
    let vs = compile(
        "uniform mat3 basis;void main(){gl_Position=vec4(0.0);}",
        GL_VERTEX_SHADER,
    )
    .unwrap();
    let mut fs=compile("uniform sampler2D image;uniform mat3 basis;
        void main(){vec3 v=basis*vec3(1.0,2.0,3.0);gl_FragColor=vec4(v,1.0)*texture2D(image,vec2(0.0));}",GL_FRAGMENT_SHADER).unwrap();
    assert!(ir::link_fragment_uniforms(&vs, &mut fs, 4));
    let (slots, count) = tgsi::sampler_uniforms(&fs);
    assert_eq!(&slots[..count], &[Some(3)]);
    assert_eq!(
        pixel(
            &fs,
            &[
                [1., 0., 0., 0.],
                [0., 2., 0., 0.],
                [0., 0., 3., 0.],
                [0.; 4]
            ]
        ),
        [1., 4., 9., 1.]
    );
}

fn demo_uniforms(program: &ir::Program, shadows: bool, rays: bool) -> Vec<[f32; 4]> {
    let mut uniforms = Vec::new();
    for var in &program.uniforms {
        let v = match var.name.as_str() {
            "uTexture" => [0.; 4],
            "uShadowMap" | "uMatColor" | "uRaytraceReflective" => [1.; 4],
            "uEyePos" | "uLightPos0" => [0., 3., 0., 0.],
            "uShadowTexelSize" if shadows => [0.001; 4],
            "uRaytraceMode" if rays => [1.; 4],
            "uRtSpherePos" => [8., 2., 0., 0.],
            "uRtSphereMetric" | "uRtBoingMetric" | "uRtCubeInv" => {
                uniforms.extend([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]]);
                [0., 0., 0., 1.]
            }
            "uRtCubePos" => [0., 1., 0., 0.],
            _ => [0.; 4],
        };
        uniforms.push(v);
    }
    uniforms
}

fn demo_sample(unit: u32, _: f32, _: f32) -> [f32; 4] {
    if unit == 0 {
        [1.; 4]
    } else {
        [0.; 4]
    }
}
const DEMO_VARYINGS: [[f32; 4]; 5] = [
    [1.; 4],
    [0.; 4],
    [0., 0., 0., 1.],
    [0., 1., 0., 0.],
    [0., 0., 0., 1.],
];

#[test]
fn real_demo_shadows_and_reflections_change_the_pixel() {
    let mut p = demo("FS_SOURCE", GL_FRAGMENT_SHADER);
    let mut exec = backend_sw::ShaderExec::new(p.num_regs, 5);
    for shadows in [true, false] {
        for rays in [true, false] {
            let u = demo_uniforms(&p, shadows, rays);
            exec.execute(&p, &[], &u, Some(&DEMO_VARYINGS), demo_sample);
            let col = exec.frag_color;
            let base = if shadows { 0.30 } else { 1.0 };
            if rays {
                assert!((col[0] - base).abs() > 0.02, "{col:?}");
            } else {
                assert!((col[0] - base).abs() < 0.001, "{col:?}");
            }
            assert_eq!(col[3], 1.0);
            let guards = std::mem::take(&mut p.guards);
            exec.execute(&p, &[], &u, Some(&DEMO_VARYINGS), demo_sample);
            assert_eq!(exec.frag_color, col);
            p.guards = guards;
        }
    }
}

#[test]
fn floor_ray_moves_with_the_soft_body_axes() {
    let p = demo("FS_SOURCE", GL_FRAGMENT_SHADER);
    let mut u = demo_uniforms(&p, false, true);
    let mut offset = 0;
    let mut metric = None;
    for var in &p.uniforms {
        match var.name.as_str() {
            "uRtCubePos" => u[offset] = [8., 1., 0., 0.],
            "uRtSpherePos" => u[offset] = [0.75, 2., 0., 0.],
            "uRtSphereMetric" => metric = Some(offset),
            _ => {}
        }
        offset += match var.name.as_str() {
            "uRtCubeInv" | "uRtSphereMetric" | "uRtBoingMetric" => 4,
            _ => 1,
        };
    }
    let mut exec = backend_sw::ShaderExec::new(p.num_regs, 5);
    exec.execute(&p, &[], &u, Some(&DEMO_VARYINGS), demo_sample);
    let wide = exec.frag_color;
    // Halving the horizontal radius makes the upward ray at x=0 miss.
    u[metric.unwrap()][0] = 4.;
    exec.execute(&p, &[], &u, Some(&DEMO_VARYINGS), demo_sample);
    let narrow = exec.frag_color;
    assert!((wide[0] - narrow[0]).abs() > 0.01, "{wide:?} {narrow:?}");
}

#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../apps/forger/src/render/surface.rs"]
mod surface;
#[path = "../../apps/forger/src/textures.rs"]
mod textures;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

mod forger_water {
    //! Exercise the actual voxel encoder and GLSL shader in the libgl interpreter.
    use super::{backend_sw, block, compile, forger, ir, surface, tgsi, world, GL_FRAGMENT_SHADER};
    use std::cell::{Cell, RefCell};

    thread_local! {
        static READS: Cell<u32> = const { Cell::new(0) };
        static TILE: Cell<u32> = const { Cell::new(0) };
        static MAP: RefCell<Vec<[u8; 4]>> = RefCell::new(vec![surface::EMPTY; 128 * 128 * 32]);
    }

    fn scene(blocks: &[(usize, usize, usize, block::Id)]) {
        let mut chunk = world::Chunk::new();
        for &(x, y, z, id) in blocks {
            chunk.set(x, surface::BASE + y, z, id);
        }
        MAP.with_borrow_mut(|map| {
            map.fill(surface::EMPTY);
            if let Some(tile) = surface::build(&chunk) {
                surface::copy_tile(map, 4, 4, &tile);
            }
        });
    }

    fn sample_map(unit: u32, u: f32, v: f32) -> [f32; 4] {
        // The materials repeat from column to column.
        let u = if unit == 2 { u.fract() } else { u };
        assert!(
            (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v),
            "unit={unit} {u},{v}"
        );
        match unit {
            0 => [0.; 4], // clear sky
            1 => {
                READS.set(READS.get() + 1);
                let idx = (v * 4096.) as usize * 128 + (u * 128.) as usize;
                MAP.with_borrow(|map| map[idx].map(|b| b as f32 / 255.))
            }
            2 => {
                let tile = (v * 8.) as u32 * 16 + (u * 16.) as u32;
                TILE.set(tile);
                match tile as block::Id {
                    block::BRICK => [1., 0., 0., 1.],
                    block::LEAVES => [0., 1., 0., 1.],
                    _ => [0., 0., 1., 1.],
                }
            }
            _ => panic!("unexpected sampler {unit}"),
        }
    }

    fn water(
        p: &ir::Program,
        offset: [f32; 2],
        sun: f32,
        dir: [f32; 3],
        shadows: bool,
    ) -> ([f32; 4], u32) {
        water_at_height(p, offset, sun, dir, shadows, 65.)
    }

    fn water_at_height(
        p: &ir::Program,
        offset: [f32; 2],
        sun: f32,
        dir: [f32; 3],
        shadows: bool,
        y: f32,
    ) -> ([f32; 4], u32) {
        let uniforms: Vec<_> = p
            .uniforms
            .iter()
            .map(|u| match u.name.as_str() {
                "uEye" => [-10., 66., 0., 0.],
                "uOffset" => [offset[0], 65., offset[1], 0.],
                "uTerrain" | "uBrightness" | "uSunColor" => [1.; 4],
                "uBlocks" => [2.; 4],
                "uRayShadows" => [shadows as u32 as f32; 4],
                "uSunDir" => [dir[0], dir[1], dir[2], 0.],
                "uSunOpacity" => [sun; 4],
                "uSunSize" => [0.9985; 4],
                "uFog" => [100., 170., 0., 0.],
                "uSkyTop" | "uSkyHorizon" | "uSkyBottom" => [0.2, 0.4, 0.8, 0.],
                "uPhase" | "uClouds" => [0.; 4],
                "uVeil" => [0.49; 4],
                name => panic!("missing test value for {name}"),
            })
            .collect();
        // Level water: no wave, no tilt, usual ripples.
        let input = [[0., y, 0., 0.], [1.; 4], [10.; 4], [0.; 4], [0., 0., 1., 0.]];
        let mut exec = backend_sw::ShaderExec::new(p.num_regs, input.len());
        READS.set(0);
        TILE.set(0);
        exec.execute(p, &[], &uniforms, Some(&input), sample_map);
        assert!(exec.frag_color.iter().all(|c| c.is_finite()));
        (exec.frag_color, READS.get())
    }

    const HERE: [f32; 2] = [-64., -64.];
    const GLINT: [f32; 3] = [0.9984, 0.056, 0.];
    const LIGHT: [f32; 3] = [-0.8, 0.6, 0.];

    #[test]
    fn first_reflected_voxel_occludes_the_sun_and_is_lit_from_the_front() {
        let p = compile(forger::FS_REFLECT, GL_FRAGMENT_SHADER).unwrap();
        let code = tgsi::compile(&p, false, 3, 0);
        assert_eq!(code.matches(": IF ").count(), 28);
        scene(&[(6, 0, 0, block::BRICK), (10, 0, 0, block::LEAVES)]);
        let (bank, reads) = water(&p, HERE, 1., GLINT, true);
        assert!((2..=4).contains(&reads), "{reads} samples, {bank:?}");
        assert!(bank[0] > bank[1] + 0.2, "{bank:?}");
        let (dark, _) = water(&p, HERE, 0., GLINT, true);
        assert_eq!(bank, dark, "no sun glint through the bank");
        let (lit, _) = water(&p, HERE, 1., LIGHT, true);
        assert!(lit[0] > dark[0] + 0.2, "{lit:?} {dark:?}");
    }

    #[test]
    fn ray_passes_under_a_bridge_and_shadow_ray_hits_the_bridge() {
        let p = compile(forger::FS_REFLECT, GL_FRAGMENT_SHADER).unwrap();
        scene(&[(4, 1, 0, block::BRICK), (6, 0, 0, block::LEAVES)]);
        let (lit, primary) = water(&p, HERE, 1., LIGHT, false);
        assert_eq!(
            TILE.get(),
            block::LEAVES as u32,
            "primary ray hit the bridge"
        );
        let (shade, total) = water(&p, HERE, 1., LIGHT, true);
        assert!(
            shade[1] > shade[0] + 0.2 && lit[1] > shade[1] + 0.2,
            "{lit:?} {shade:?}"
        );
        assert!(total > primary, "missing shadow samples");
        scene(&[(6, 0, 0, block::LEAVES)]);
        assert_eq!(
            water(&p, HERE, 1., LIGHT, true).0,
            lit,
            "removing bridge restores sun"
        );
    }

    #[test]
    fn rising_ray_samples_the_underside_material() {
        let p = compile(forger::FS_REFLECT, GL_FRAGMENT_SHADER).unwrap();
        scene(&[(3, 1, 0, block::GRASS), (4, 1, 0, block::GRASS)]);
        // The ray reaches the next height plane just under 16 blocks away.
        water(&p, [-52., -64.], 1., LIGHT, true);
        assert_eq!(TILE.get(), block::DIRT as u32);
    }

    #[test]
    fn perspective_roundoff_does_not_punch_sky_holes_in_water_reflections() {
        let p = compile(forger::FS_REFLECT, GL_FRAGMENT_SHADER).unwrap();
        scene(&[(6, 0, 0, block::BRICK)]);
        let (expected, _) = water(&p, HERE, 1., LIGHT, true);
        for y in [64.99998, 64.999992, 65.00001, 65.00002] {
            let (color, _) = water_at_height(&p, HERE, 1., LIGHT, true, y);
            assert_eq!(TILE.get(), block::BRICK as u32, "lost hit at y={y}");
            for i in 0..4 {
                assert!((color[i] - expected[i]).abs() < 0.0001);
            }
        }
        water_at_height(&p, HERE, 1., LIGHT, true, 64.);
        assert_eq!(TILE.get(), 0, "a genuinely lower surface must still miss");
    }

    #[test]
    fn corner_crossing_does_not_skip_the_first_occupied_voxel() {
        let p = compile(forger::FS_REFLECT, GL_FRAGMENT_SHADER).unwrap();
        scene(&[(6, 0, 0, block::BRICK), (10, 0, 1, block::LEAVES)]);
        // At this angle the ray crosses z=65 about 0.06 block after
        // entering x=70. A fixed-length march can skip the entire brick.
        water(&p, [-64., -64.975], 1., GLINT, false);
        assert_eq!(TILE.get(), block::BRICK as u32);
        water(&p, [-64., -64.976], 1., GLINT, false);
        assert_eq!(TILE.get(), block::LEAVES as u32);
    }

    #[test]
    fn a_ray_leaving_the_volume_cannot_hit_repeated_lakeshore_texels() {
        let p = compile(forger::FS_REFLECT, GL_FRAGMENT_SHADER).unwrap();
        // Put a full block directly at the far border and start a tiny
        // distance from the opposite edge facing out of the volume.
        let mut chunk = world::Chunk::new();
        chunk.set(0, surface::BASE, 0, block::BRICK);
        MAP.with_borrow_mut(|map| {
            map.fill(surface::EMPTY);
            surface::copy_tile(map, 0, 4, &surface::build(&chunk).unwrap());
        });
        let (sky, reads) = water(&p, [-127.99, -64.], 0., GLINT, false);
        assert_eq!(reads, 1);
        assert_eq!(TILE.get(), 0);
        assert!(sky[2] > sky[0], "{sky:?}");
    }

    #[test]
    fn outside_the_map_reflects_the_sky_and_plain_water_does_not_trace() {
        let p = compile(forger::FS_REFLECT, GL_FRAGMENT_SHADER).unwrap();
        scene(&[(6, 0, 0, block::BRICK)]);
        let (sky, reads) = water(&p, [-140., -64.], 0., GLINT, true);
        assert_eq!(reads, 0);
        assert!(sky[2] > sky[0], "{sky:?}");
        let (sun, _) = water(&p, [-140., -64.], 1., GLINT, true);
        assert!(sun[0] > sky[0] + 0.4, "{sun:?} {sky:?}");
        let plain = compile(forger::FS_WATER, GL_FRAGMENT_SHADER).unwrap();
        assert_eq!(water(&plain, HERE, 1., GLINT, true).1, 0);
    }
}

#[test]
#[ignore = "host microbenchmark, run with --ignored --nocapture"]
fn benchmark_inactive_effects() {
    use std::{hint::black_box, time::Instant};
    let mut p = demo("FS_SOURCE", GL_FRAGMENT_SHADER);
    let u = demo_uniforms(&p, false, false);
    let mut exec = backend_sw::ShaderExec::new(p.num_regs, 5);
    let guards = std::mem::take(&mut p.guards);
    for use_guards in [false, true] {
        if use_guards {
            p.guards = guards.clone();
        }
        let mut times = [0u128; 7];
        for t in &mut times {
            let start = Instant::now();
            for _ in 0..20_000 {
                exec.execute(
                    black_box(&p),
                    &[],
                    black_box(&u),
                    Some(&DEMO_VARYINGS),
                    demo_sample,
                );
                black_box(exec.frag_color);
            }
            *t = start.elapsed().as_nanos() / 20_000;
        }
        times.sort();
        eprintln!(
            "Skip inactive blocks = {use_guards}, median {} ns per pixel",
            times[3]
        );
    }
}

#[test]
fn interpolators_bind_by_name_and_reject_missing_or_excess_inputs() {
    let vs = compile(
        "varying float fog;varying vec3 color;varying vec2 uv;
        void main(){gl_Position=vec4(0.0);}",
        GL_VERTEX_SHADER,
    )
    .unwrap();
    let mut fs = compile(
        "varying vec2 uv; varying float fog;
        void main(){gl_FragColor=vec4(uv.x,uv.y,fog,1.0);}",
        GL_FRAGMENT_SHADER,
    )
    .unwrap();
    assert!(!ir::link_varyings(&vs, &mut fs, 2));
    assert!(ir::link_varyings(&vs, &mut fs, 3));
    let mut exec = backend_sw::ShaderExec::new(fs.num_regs, 3);
    exec.execute(
        &fs,
        &[],
        &[],
        Some(&[[3.; 4], [0.; 4], [1., 2., 0., 0.]]),
        demo_sample,
    );
    assert_eq!(exec.frag_color, [1., 2., 3., 1.]);
    let mut bad = compile(
        "varying vec3 uv; void main(){gl_FragColor=vec4(uv,1.0);}",
        GL_FRAGMENT_SHADER,
    )
    .unwrap();
    assert!(!ir::link_varyings(&vs, &mut bad, 3));
}

#[test]
fn forger_terrain_uvs_and_normals_follow_the_same_material_on_cpu() {
    fn sample(unit: u32, u: f32, v: f32) -> [f32; 4] {
        match unit {
            0 | 1 => {
                let (left, top, right, bottom) = textures::block_uv(block::GRASS);
                assert!(
                    u >= left - 1e-6 && u <= right + 1e-6 && v >= top - 1e-6 && v <= bottom + 1e-6,
                    "out of tile on sampler {unit}: {u},{v}"
                );
                if unit == 0 {
                    [u + 0.25, v, 0.5, 1.0]
                } else {
                    [0.8, 0.5, 0.9, 0.]
                }
            }
            2 => [0.5; 4],
            _ => panic!("unexpected fetch on unit {unit}"),
        }
    }
    let p = compile(forger::FS_BLOCK, GL_FRAGMENT_SHADER).unwrap();
    let uniforms: Vec<_> = p
        .uniforms
        .iter()
        .map(|u| match u.name.as_str() {
            "uTexture" => [0.; 4],
            "uNormalMap" => [1.; 4],
            "uVariation" => [2.; 4],
            "uShadowMap" => [7.; 4],
            "uFogStart" => [40.; 4],
            "uFogEnd" => [60.; 4],
            _ => [0.; 4],
        })
        .collect();
    let draw = |uv: [f32; 4], d: f32, sun: f32| {
        let inputs = [
            uv,
            [0.65; 4],
            [d; 4],
            [0.; 4],
            [0.; 4],
            [-3.0, 2.0, 0.0, 0.0],
            [sun, 0., 0., 0.],
            [0.2; 4],
        ];
        let mut exec = backend_sw::ShaderExec::new(p.num_regs, inputs.len());
        exec.execute(&p, &[], &uniforms, Some(&inputs), sample);
        exec.frag_color
    };
    let tiled = [0.2, 0.06, 0., 0.];
    let (left, top, _, _) = textures::block_uv(block::GRASS);
    let explicit = [-left, top, 0., 0.];
    let lit = draw(tiled, 3., 1.);
    let dark = draw(tiled, 3., -1.);
    assert!(lit[0] > dark[0] + 0.08, "{lit:?} {dark:?}");
    let curved = draw(explicit, 3., 1.);
    for i in 0..3 {
        assert!((lit[i] - curved[i]).abs() < 0.0001);
    }
    assert_eq!(draw(tiled, 28., 1.), draw(tiled, 28., -1.));
}

#[path = "../../libs/libgl/src/rasterizer/terrain.rs"]
mod terrain;

#[test]
fn terrain_fast_path_matches_the_interpreter_with_shadows_fog_and_normal_maps() {
    fn sample(unit: u32, u: f32, v: f32) -> [f32; 4] {
        match unit {
            0 => [u, v, 0.42, 0.32],
            1 => [0.73, 0.64, 0.91, 0.85],
            2 => [u * 0.25 + v * 0.6; 4],
            3 => [if u > 0.5 || v > 0.5 { 1.0 } else { 0.25 }; 4],
            _ => panic!(),
        }
    }
    assert_eq!(forger::FS_BLOCK, terrain::SOURCE);
    let fs = compile(terrain::SOURCE, GL_FRAGMENT_SHADER).unwrap();
    let mut exec = backend_sw::ShaderExec::new(fs.num_regs, 8);
    for strength in [0., 0.72] {
        let params = terrain::Terrain {
            textures: [0, 1, 2, 3],
            fog: [0.54, 0.63, 0.89],
            start: 15.,
            inv_range: 1. / 23.,
            strength,
            texel: [0.0015; 2],
        };
        let uniforms: Vec<_> = fs
            .uniforms
            .iter()
            .map(|u| match u.name.as_str() {
                "uTexture" => [0.; 4],
                "uNormalMap" => [1.; 4],
                "uVariation" => [2.; 4],
                "uShadowMap" => [3.; 4],
                "uFogColor" => [0.54, 0.63, 0.89, 0.],
                "uFogStart" => [15.; 4],
                "uFogEnd" => [38.; 4],
                "uShadowStrength" => [strength; 4],
                "uShadowTexelSize" => [0.0015; 4],
                _ => panic!(),
            })
            .collect();
        for sign in [1., -1.] {
            for distance in [0., 3.125, 11., 17., 24., 37., 48.] {
                let vertex = |f: f32| {
                    [
                        [sign * (0.64 + f * 0.04), 0.24 - f * 0.10, 0., 0.],
                        [0.84 + f * 0.18; 4],
                        [distance + f; 4],
                        [0., 0., 0., 1.],
                        [f * 0.65; 4],
                        [-1.88 + f * 1.35, 1.97 - f * 0.7, 0.65 + f * 0.25, 0.],
                        [f * 0.45, 0.28, 0.85, 0.],
                        [-0.1 - f * 0.86, 1.23 + f * 0.25, 0., 0.],
                    ]
                };
                let a = vertex(0.0);
                let b = vertex(0.5);
                let c = vertex(1.0);
                for weights in [[1., 0., 0.], [0.25, 0.625, 0.125], [0.1, 0.2, 0.7]] {
                    let actual =
                        params.shade([&a, &b, &c], weights, |i, u, v| sample(i as u32, u, v));
                    let varyings = [0, 1, 2, 3, 4, 5, 6, 7].map(|i| {
                        [0, 1, 2, 3].map(|j| {
                            weights[0] * a[i][j] + weights[1] * b[i][j] + weights[2] * c[i][j]
                        })
                    });
                    exec.execute(&fs, &[], &uniforms, Some(&varyings), sample);
                    for (i, shift) in [16, 8, 0, 24].into_iter().enumerate() {
                        let fast = ((actual >> shift) & 255) as f32;
                        let reference = exec.frag_color[i].clamp(0., 1.) * 255.;
                        assert!((fast-reference).abs()<=1.0,"channel {i}: {fast} vs {reference} sign={sign} d={distance} s={strength}");
                    }
                }
            }
        }
    }
}

#[test]
fn matrix_products_transform_all_columns_before_applying_the_vertex() {
    let p = compile(
        "uniform mat4 scale; uniform mat4 shift; attribute vec4 pos;
        void main(){gl_Position=scale*shift*pos;}",
        GL_VERTEX_SHADER,
    )
    .unwrap();
    let mut exec = backend_sw::ShaderExec::new(p.num_regs, 0);
    let matrices = [
        [2., 0., 0., 0.],
        [0., 3., 0., 0.],
        [0., 0., 4., 0.],
        [0., 0., 0., 1.],
        [1., 0., 0., 0.],
        [0., 1., 0., 0.],
        [0., 0., 1., 0.],
        [5., 6., 7., 1.],
    ];
    exec.execute(&p, &[[1., 2., 3., 1.]], &matrices, None, |_, _, _| [0.; 4]);
    assert_eq!(exec.position, [12., 24., 40., 1.]);
}

#[test]
fn mat3_products_preserve_the_column_layout_in_a_local_matrix() {
    let p = compile(
        "uniform mat3 scale; uniform mat3 shift;
        void main(){mat3 m=scale*shift;vec3 v=m*vec3(1.,2.,1.);gl_FragColor=vec4(v,1.);}",
        GL_FRAGMENT_SHADER,
    )
    .unwrap();
    let matrices = [
        [2., 0., 0., 0.],
        [0., 3., 0., 0.],
        [0., 0., 1., 0.],
        [1., 0., 0., 0.],
        [0., 1., 0., 0.],
        [5., 6., 1., 0.],
    ];
    assert_eq!(pixel(&p, &matrices), [12., 24., 1., 1.]);
}

#[path = "../../apps/forger/src/render/gpu_shaders.rs"]
mod forger_gpu;

/// Where the shader of the land puts a point that lies this far away.
fn seen_at(p: &ir::Program, away: f32, morph: [f32; 3], at: [f32; 3], uv: [f32; 2], stuff: f32) -> [f32; 4] {
    let mut uniforms = Vec::new();
    for u in &p.uniforms {
        match u.name.as_str() {
            "uMVP" | "uLightMVP" => uniforms.extend([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]]),
            "uEye" => uniforms.push([at[0] - away, 70.0, at[2], 0.0]),
            "uMorph" => uniforms.push([morph[0], morph[1], morph[2], 0.0]),
            _ => uniforms.push([0.0; 4]),
        }
    }
    let inputs: Vec<[f32; 4]> = p
        .attributes
        .iter()
        .map(|a| match a.name.as_str() {
            "aPosition" => [at[0], at[1], at[2], 1.0],
            "aTexCoord" => [uv[0], uv[1], 0.0, 1.0],
            "aTranslucency" => [stuff, 0.0, 0.0, 1.0],
            _ => [1.0, 0.0, 0.0, 1.0],
        })
        .collect();
    let mut exec = backend_sw::ShaderExec::new(p.num_regs, 0);
    exec.execute(p, &inputs, &uniforms, None, |_, _, _| [0.; 4]);
    exec.position
}

/// Whoever walks through a wood must not see anything jump.
#[test]
fn shapes_reach_the_next_level_of_detail_step_by_step() {
    let p = compile(forger_gpu::VS_TERRAIN, GL_VERTEX_SHADER).unwrap();
    let morph = [70.0, 1.0 / 30.0, 1.0];
    // A point of the ground that has to sink by six blocks.
    let land = |away| seen_at(&p, away, morph, [102.0, 80.0, -41.0], [-0.03, (0.5 - 6.0 / 64.0) * 0.125], 0.0128);
    assert!((land(60.0)[1] - 80.0).abs() < 0.001 && (land(101.0)[1] - 74.0).abs() < 0.01, "{:?}", land(101.0));
    for i in 0..1000 {
        let away = 60.0 + i as f32 * 0.05;
        let (a, b) = (land(away), land(away + 0.05));
        assert!((0..3).all(|k| (a[k] - b[k]).abs() < 0.02), "jumps at {away}");
    }
    // Stone, wood, leaves and tufts of grass stay where they are.
    for (uv, stuff) in [([0.3, 0.2], 0.0), ([-0.3, 0.2], 0.0), ([-0.3, 0.2], 0.35), ([-0.3, 0.2], 0.65)] {
        assert_eq!(seen_at(&p, 200.0, morph, [103.2, 81.1, -40.7], uv, stuff)[..3], [103.2, 81.1, -40.7]);
    }
}

/// Water in the pores makes the land darker, never paler, from wherever it is
/// seen. Lacquer and metal keep their colour.
#[test]
fn rain_darkens_what_soaks_it_up() {
    thread_local!(static TILE: std::cell::Cell<[f32; 3]> = const { std::cell::Cell::new([0.0; 3]) });
    let p = compile(forger_gpu::FS_TERRAIN, GL_FRAGMENT_SHADER).unwrap();
    let bright = |tile: [f32; 3], stuff: f32, wet: f32, away: f32| {
        let mut uniforms = Vec::new();
        for u in &p.uniforms {
            match u.name.as_str() {
                "uTexture" => uniforms.push([0.0; 4]),
                "uNormalMap" => uniforms.push([1.0; 4]),
                "uVariation" => uniforms.push([2.0; 4]),
                "uGround" => uniforms.push([0.0, wet, 0.0, 0.0]),
                "uEye" => uniforms.push([40.0 - away, 91.6, 40.0, 0.0]),
                "uSunDir" => uniforms.push([0.3, 0.9, 0.3, 0.0]),
                "uSunLight" => uniforms.push([0.5, 0.5, 0.5, 0.0]),
                "uSkyLight" => uniforms.push([0.6, 0.7, 0.8, 0.0]),
                "uBounce" => uniforms.push([0.2, 0.2, 0.2, 0.0]),
                "uFog" => uniforms.push([0.0, 9000.0, 0.0, 0.0]),
                _ => uniforms.push([0.0; 4]),
            }
        }
        let inputs: Vec<[f32; 4]> = p.varyings.iter().map(|v| match v.name.as_str() {
            "vTexCoord" => [-0.2, 0.2, 0.0, 0.0],
            "vWorld" => [40.0, 90.0, 40.0, 0.0],
            "vNormal" => [0.0, 1.0, 0.0, 0.0],
            "vSurface" => [1.0, stuff, away, 1.0],
            _ => [0.0; 4],
        }).collect();
        TILE.set(tile);
        let mut exec = backend_sw::ShaderExec::new(p.num_regs, 0);
        exec.execute(&p, &[], &uniforms, Some(&inputs), |unit, _, _| match unit {
            0 => { let t = TILE.get(); [t[0], t[1], t[2], 0.5] }
            1 => [0.5, 0.5, 1.0, 0.0],
            _ => [0.43; 4],
        });
        let c = exec.frag_color;
        c[0] * 0.3 + c[1] * 0.6 + c[2] * 0.1
    };
    for (name, tile, stuff) in [
        ("grass", [0.33, 0.53, 0.17], 0.06), ("blade", [0.33, 0.53, 0.17], 0.35), ("leaves", [0.24, 0.49, 0.21], 0.65), ("earth", [0.47, 0.33, 0.22], 0.0),
        ("sand", [0.86, 0.78, 0.56], 0.0), ("wood", [0.66, 0.48, 0.28], 0.0), ("brick", [0.6, 0.28, 0.22], 0.0), ("basalt", [0.2, 0.2, 0.22], 0.0),
    ] {
        // At the feet, and far away at a flat angle.
        for away in [0.5, 4.0, 12.0, 60.0] {
            let [dry, damp, wet] = [0.0, 0.5, 1.0].map(|w| bright(tile, stuff, w, away));
            assert!(dry > 0.001 && wet < dry * 0.85 && wet > dry * 0.3 && damp < dry && damp > wet, "{name} at {away}: {dry} {damp} {wet}");
        }
    }
    let [dry, wet] = [0.0, 1.0].map(|w| bright([0.6, 0.28, 0.22], -0.3, w, 4.0));
    assert!((dry - wet).abs() < dry * 0.02, "lacquer: {dry} {wet}");
}

/// Boughs give way to the wind with and without a card for 3D, by the same
/// amount sideways. Trunks, blocks and the land stay where they are.
#[test]
fn only_boughs_give_way_to_the_wind() {
    let at = |source: &str, normal: [f32; 3], uv: f32, stuff: f32, gale: [f32; 2]| {
        let p = compile(source, GL_VERTEX_SHADER).unwrap();
        let mut uniforms = Vec::new();
        for u in &p.uniforms {
            match u.name.as_str() {
                "uMVP" | "uLightMVP" => uniforms.extend([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]]),
                "uGale" => uniforms.push([gale[0], gale[1], 0.0, 0.0]),
                "uSunDir" => uniforms.push([0.0, 1.0, 0.0, 0.0]),
                "uWind" => uniforms.push([1.0, 2.0, 0.0, 0.0]),
                _ => uniforms.push([0.0; 4]),
            }
        }
        let inputs: Vec<[f32; 4]> = p.attributes.iter().map(|a| match a.name.as_str() {
            "aPosition" => [118.0, 71.0, 102.0, 1.0],
            "aTexCoord" => [uv, 0.2, 0.0, 1.0],
            "aNormal" => [normal[0], normal[1], normal[2], 1.0],
            "aTranslucency" => [stuff; 4],
            _ => [1.0; 4],
        }).collect();
        let mut exec = backend_sw::ShaderExec::new(p.num_regs, p.varyings.len());
        exec.execute(&p, &inputs, &uniforms, None, |_, _, _| [0.; 4]);
        exec.position
    };
    let both = [forger::VS_BLOCK, forger_gpu::VS_TERRAIN];
    let tip = both.map(|s| at(s, [0.0, 0.8, 0.0], -0.3, 0.65, [0.9, 0.3]));
    for p in tip {
        assert!(p[0] - 118.0 > 0.02 && p[0] - 118.0 < 0.9 && p[3] == 1.0, "{p:?}");
        assert!((p[2] - 102.0 - (p[0] - 118.0) / 3.0).abs() < 0.001, "{p:?}");
    }
    assert!((tip[0][0] - tip[1][0]).abs() < 0.001 && (tip[0][2] - tip[1][2]).abs() < 0.001);
    // The shadow of a bough falls from where it is seen. The land moves in
    // neither, whichever normal it has.
    for normal in [[0.0, 0.8, 0.0], [0.3, 0.6, 0.2], [0.0, 1.0, 0.0], [0.0, 3.4, 0.0], [0.0, 7.0, 0.0]] {
        for (uv, stuff) in [(-0.3, 0.65), (-0.3, 0.0), (0.3, 0.0), (-0.3, 0.03)] {
            let [seen, shade] = [forger_gpu::VS_TERRAIN, forger_gpu::VS_SHADOW].map(|s| at(s, normal, uv, stuff, [0.9, 0.3]));
            assert!((0..4).all(|k| (seen[k] - shade[k]).abs() < 0.0001), "{normal:?} {uv} {stuff}: {seen:?} {shade:?}");
        }
    }
    for s in both {
        for (normal, uv, stuff) in [([0.0, 1.0, 0.0], -0.3, 0.65), ([0.0, 0.8, 0.0], 0.3, 0.0), ([0.0, 0.8, 0.0], -0.3, 0.03)] {
            assert_eq!(at(s, normal, uv, stuff, [0.9, 0.3]), [118.0, 71.0, 102.0, 1.0]);
        }
    }
}

/// Land in the shade of trees is dark where no shadow map reaches, and only
/// there. Boughs with the same normals keep their light.
#[test]
fn only_far_land_carries_its_own_shade() {
    let p = compile(forger_gpu::VS_TERRAIN, GL_VERTEX_SHADER).unwrap();
    let surface = p.varyings.iter().position(|v| v.name == "vSurface").unwrap();
    let sunlit = |away: f32, size: f32, stuff: f32| {
        let uniforms: Vec<[f32; 4]> = p.uniforms.iter().flat_map(|u| match u.name.as_str() {
            "uMVP" | "uLightMVP" => vec![[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]],
            "uEye" => vec![[8.0 - away, 90.0, 2.0, 0.0]],
            "uSunDir" => vec![[0.0, 1.0, 0.0, 0.0]],
            _ => vec![[0.0; 4]],
        }).collect();
        let inputs: Vec<[f32; 4]> = p.attributes.iter().map(|a| match a.name.as_str() {
            "aPosition" => [8.0, 71.0, 2.0, 1.0],
            "aTexCoord" => [-0.3, 0.2, 0.0, 1.0],
            "aNormal" => [0.0, size, 0.0, 1.0],
            "aLight" => [1.0; 4],
            _ => [stuff; 4],
        }).collect();
        let mut exec = backend_sw::ShaderExec::new(p.num_regs, p.varyings.len());
        exec.execute(&p, &inputs, &uniforms, None, |_, _, _| [0.; 4]);
        exec.varyings[surface][3]
    };
    assert_eq!([sunlit(30.0, 0.8, 0.03), sunlit(200.0, 1.0, 0.03), sunlit(200.0, 0.8, 0.0)], [1.0; 3]);
    assert!((sunlit(200.0, 0.8, 0.03) - 0.2).abs() < 0.01 && (sunlit(200.0, 0.9, 0.03) - 0.6).abs() < 0.01);
    let between = sunlit(66.0, 0.8, 0.03);
    assert!(between > 0.3 && between < 0.9, "{between}");
}

/// The dark middle of a sunflower swings as far as its bright petals do.
#[test]
fn the_head_of_a_sunflower_swings_as_one() {
    let p = compile(forger_gpu::VS_TERRAIN, GL_VERTEX_SHADER).unwrap();
    let at = |light: f32, stuff: f32| {
        let uniforms: Vec<[f32; 4]> = p.uniforms.iter().flat_map(|u| match u.name.as_str() {
            "uMVP" | "uLightMVP" => vec![[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]],
            "uWind" => vec![[1.0, 2.0, 1.0, 0.0]],
            "uSunDir" => vec![[0.0, 1.0, 0.0, 0.0]],
            _ => vec![[0.0; 4]],
        }).collect();
        let inputs: Vec<[f32; 4]> = p.attributes.iter().map(|a| match a.name.as_str() {
            "aPosition" => [8.0, 71.0, 2.0, 1.0],
            "aTexCoord" => [-0.3, 0.2, 0.0, 1.0],
            "aNormal" => [0.0, 0.0, 1.0, 1.0],
            "aLight" => [light; 4],
            _ => [stuff; 4],
        }).collect();
        let mut exec = backend_sw::ShaderExec::new(p.num_regs, p.varyings.len());
        exec.execute(&p, &inputs, &uniforms, None, |_, _, _| [0.; 4]);
        exec.position
    };
    let petal = at(0.8, 0.22);
    assert!((petal[0] - 8.0).abs() > 0.01, "{petal:?}");
    assert_eq!(petal, at(0.3, 0.22));
    // It stays on its stalk, and other plants bend as before.
    assert!((petal[0] - at(0.88, 0.2)[0]).abs() < 0.0001);
    assert!((at(0.8, 0.2)[0] - at(0.5, 0.2)[0]).abs() > 0.01);
}

/// A long edge of a merged lake face meets several little faces on the
/// other side. Their phases and wind strength must agree all along the edge.
#[test]
fn ripples_agree_on_both_sides_of_a_subdivided_water_edge() {
    let p = compile(forger::VS_WATER, GL_VERTEX_SHADER).unwrap();
    let uniforms: Vec<[f32; 4]> = p.uniforms.iter().flat_map(|u| match u.name.as_str() {
        "uMVP" => vec![[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]],
        _ => vec![[0.; 4]],
    }).collect();
    let corner = |z: f32, varying: usize| {
        let inputs: Vec<[f32; 4]> = p.attributes.iter().map(|a| match a.name.as_str() {
            "aPosition" => [16., 65., z, 1.],
            "aNormal" => [0., 1., 0., 0.],
            "aLight" => [1.; 4],
            _ => [0.; 4],
        }).collect();
        let mut exec = backend_sw::ShaderExec::new(p.num_regs, p.varyings.len());
        exec.execute(&p, &inputs, &uniforms, None, |_, _, _| [0.; 4]);
        exec.varyings[varying]
    };
    for name in ["vWave", "vTilt"] {
        let index = p.varyings.iter().position(|v| v.name == name).unwrap();
        let (a, b) = (corner(0., index), corner(16., index));
        for z in [4., 8., 12.] {
            let at = corner(z, index);
            for k in 0..3 {
                let along = a[k] + (b[k] - a[k]) * (z / 16.);
                assert!((at[k] - along).abs() < 0.0001, "{name}[{k}] at {z}: {} vs {along}", at[k]);
            }
        }
    }
}

/// Nothing is left of the water where it ends, though it mirrors the sky.
#[test]
fn water_fades_out_at_its_edge() {
    let p = compile(forger::VS_WATER, GL_VERTEX_SHADER).unwrap();
    let rim = p.varyings.iter().position(|v| v.name == "vRim").unwrap();
    let edge = |light: f32, basin: f32, bank: f32| {
        let uniforms: Vec<[f32; 4]> = p.uniforms.iter().flat_map(|u| if u.name == "uMVP" { vec![[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]] } else { vec![[0.0; 4]] }).collect();
        let inputs: Vec<[f32; 4]> = p.attributes.iter().map(|a| match a.name.as_str() {
            "aPosition" => [8.0, 65.0, 2.0, 1.0],
            "aTexCoord" => [0.0, basin, 0.0, 1.0],
            "aNormal" => [0., 1.0 + bank, 0., 0.],
            _ => [light; 4],
        }).collect();
        let mut exec = backend_sw::ShaderExec::new(p.num_regs, p.varyings.len());
        exec.execute(&p, &inputs, &uniforms, None, |_, _, _| [0.; 4]);
        exec.varyings[rim][0]
    };
    let at = |light, basin| edge(light, basin, 0.0);
    for basin in [2.0, 2.5, 3.0] {
        assert!((edge(0.125, basin, 0.58) - 0.42).abs() < 0.001);
    }
    assert!(at(-0.8, 0.0) < 0.01 && at(-1.1, 0.0) < 0.0);
    assert!(at(-0.6, 0.0) > 0.2 && at(-0.6, 0.0) < 0.8);
    assert!(at(0.1, 0.0) >= 1.0 && at(-0.8, 2.5) >= 1.0, "a basin has walls");
}

/// Foam lies where the water ends, also while a river rises.
#[test]
fn foam_follows_high_water_onto_the_land() {
    let p = compile(forger_gpu::VS_SHORE, GL_VERTEX_SHADER).unwrap();
    let shore = |rise: f32, uv: [f32; 2]| {
        let mut uniforms = Vec::new();
        for u in &p.uniforms {
            match u.name.as_str() {
                "uMVP" => uniforms.extend([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]]),
                _ => uniforms.push([rise, 0.0, 0.0, 0.0]),
            }
        }
        let inputs: Vec<[f32; 4]> = p.attributes.iter().map(|a| match a.name.as_str() {
            "aTexCoord" => [uv[0], uv[1], 0.0, 1.0],
            "aPosition" => [5.0, if uv[0] < 0.0 { 62.95 } else { 63.0 }, 7.0, 1.0],
            _ => [0.06, 0.0, 0.0, 1.0],
        }).collect();
        let mut exec = backend_sw::ShaderExec::new(p.num_regs, p.varyings.len());
        exec.execute(&p, &inputs, &uniforms, None, |_, _, _| [0.; 4]);
        let slot = p.varyings.iter().position(|v| v.name == "vShore").unwrap();
        exec.varyings[slot][0]
    };
    // The bank of the river has foam as long as the water does not leave it.
    for rise in [-0.05, 0.0, 0.05] {
        assert!((shore(rise, [1.0, 0.0]) - 1.0).abs() < 0.001 && shore(rise, [-1.0, 0.5]).abs() < 0.001, "{rise}");
    }
    // The light of 0.06 stands for 0.48 blocks of water. The line gets there
    // when the level has sunk that far, and comes closer on the way.
    let low = [-0.2, -0.3, -0.35, -0.476].map(|rise| shore(rise, [0.0, 0.0]));
    assert!(low.windows(2).all(|w| w[0] < w[1]) && low[0] < 0.1 && (low[3] - 1.0).abs() < 0.01, "{low:?}");
    // On level ground it lies where the water gets thin, on a slope where the
    // slope comes out of it.
    for rise in [0.1, 0.2, 0.5, 0.9] {
        assert!(shore(rise, [1.0, 0.0]) <= 0.0, "old line at {rise}");
        // River and land agree where they meet.
        for bank in [0.0, 0.3, 1.0] {
            let (river, land) = (shore(rise, [1.0 + bank, 0.0]), shore(rise, [-1.0 - bank, 0.0]));
            assert!((river - land).abs() < 1.5, "{rise} {bank}: {river} {land}");
        }
        assert!((shore(rise, [-1.0, 1.0 - 0.05 / rise]) - 1.0).abs() < 0.01, "level ground at {rise}");
        assert!((shore(rise, [-1.0 - (rise * 0.7 - 0.05), 0.3]) - 1.0).abs() < 0.01, "slope at {rise}");
    }
    assert!(shore(0.5, [-1.0, 0.2]) == 0.0 && shore(0.5, [0.0, 0.0]) == 0.0, "open water");
    // Just risen water is not foam as a whole, only its edge.
    for rise in [0.08, 0.1, 0.15, 0.2] {
        assert!(shore(rise, [-1.0, 0.0]) < 0.35, "all white at {rise}: {}", shore(rise, [-1.0, 0.0]));
    }
}

#[test]
fn nested_discard_skips_only_selected_fragments() {
    let p = compile("uniform vec2 flags; void main() {
        if (flags.x > 0.0) {
            if (flags.y > 0.0) { gl_FragColor = vec4(0.0); } else { discard; }
        }
        gl_FragColor = vec4(1.0);
    }", types::GL_FRAGMENT_SHADER).unwrap();
    let mut exec = backend_sw::ShaderExec::new(p.num_regs, 0);
    for (x, y, discard) in [(0., 0., false), (1., 0., true), (1., 1., false), (0., 1., false)] {
        exec.reset_fragment();
        exec.execute(&p, &[], &[[x, y, 0., 0.]], None, |_, _, _| unreachable!());
        assert_eq!(exec.discarded, discard);
        if !discard {
            assert_eq!(exec.frag_color, [1.; 4]);
        }
    }
    for (source, reason) in [
        ("void main() { for (int i=0; i<0; i=i+1) { if (true) discard; } }", "inside a loop"),
        ("void helper() { if (true) discard; } void main() { gl_FragColor = vec4(1.0); }", "outside main"),
    ] {
        let error = compile(source, types::GL_FRAGMENT_SHADER).err().unwrap();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn office_windows_have_independent_twilight_and_leave_lamps_alone() {
    for (source, slot) in [(forger_gpu::VS_TERRAIN, "vSurface"), (forger::VS_BLOCK, "vLighting")] {
        let p = compile(source, GL_VERTEX_SHADER).unwrap();
        let shade = |mark: f32, sun: f32| {
            let mut uniforms = Vec::new();
            for u in &p.uniforms {
                match u.name.as_str() {
                    "uMVP" | "uLightMVP" => uniforms.extend([[1.,0.,0.,0.],[0.,1.,0.,0.],[0.,0.,1.,0.],[0.,0.,0.,1.]]),
                    // With a card for 3D this is the way to the moon at night.
                    "uSunDir" => uniforms.push([0., if slot == "vSurface" { sun.abs() } else { sun }, 1., 0.]),
                    "uSunHeight" => uniforms.push([sun, 0., 0., 0.]),
                    "uSunBrightness" => uniforms.push([0.6,0.,0.,0.]),
                    _ => uniforms.push([0.;4]),
                }
            }
            let inputs: Vec<_> = p.attributes.iter().map(|a| match a.name.as_str() {
                "aLight" => [2.5, 0., 0., 0.],
                "aTranslucency" => [mark, 0., 0., 0.],
                "aNormal" => [1.,0.,0.,0.],
                _ => [0.;4],
            }).collect();
            let mut exec = backend_sw::ShaderExec::new(p.num_regs, p.varyings.len());
            exec.execute(&p, &inputs, &uniforms, None, |_,_,_| [0.;4]);
            exec.varyings[p.varyings.iter().position(|v| v.name == slot).unwrap()][0]
        };
        let early = -4.1;
        let late = -4.9;
        assert!(shade(early, 0.7) < shade(early, 0.0), "{slot} {} {} {}", shade(early, 0.7), shade(early, 0.0), shade(late, -0.5));
        assert!(shade(early, 0.0) > shade(late, 0.0));
        assert!(shade(late, 0.0) < shade(late, -0.5));
        assert_eq!(shade(0., 0.7), shade(0., -0.5));
    }
}

#[test]
fn rooftop_red_glass_fades_with_the_tower_even_off_axis() {
    let p = compile(forger::FS_GLASS_REFRACT, GL_FRAGMENT_SHADER).unwrap();
    let uniforms: Vec<_> = p.uniforms.iter().map(|u| match u.name.as_str() {
        "uEye" => [0., 150., 0., 0.],
        "uFog" => [0.00015, 100., 0., 0.],
        "uBrightness" => [1.; 4],
        "uCamRight" => [1., 0., 0., 0.],
        "uCamUp" | "uSunDir" => [0., 1., 0., 0.],
        _ => [0.; 4],
    }).collect();
    let draw = |range: f32| {
        let inputs: Vec<_> = p.varyings.iter().map(|v| match v.name.as_str() {
            "vSurface" => [0.6 * range, 150., 0.8 * range, 0.],
            "vNormal" => [0., 0., -2., 0.],
            "vPlace" => [0.4 * range, 0., 0.8 * range, 0.],
            "vRim" => [0., 0., 0.5, 0.5],
            _ => [0.; 4],
        }).collect();
        let mut exec = backend_sw::ShaderExec::new(p.num_regs, inputs.len());
        exec.execute(&p, &[], &uniforms, Some(&inputs), |_, x, y| [x, y, 0.5, 1.]);
        exec.frag_color
    };
    let near = draw(10.);
    assert!(near[0] > near[1] + 0.2, "{near:?}");
    let middle = draw(90.);
    assert!(middle[1] > near[1] && middle[1] < 0.49, "{middle:?}");
    let far = draw(101.);
    for (got, want) in far.into_iter().zip([0.75, 0.5, 0.5, 1.]) {
        assert!((got - want).abs() < 0.0001, "{far:?}");
    }
}
