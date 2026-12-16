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
pub mod math;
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
    pub use super::math;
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
fn oversize_programs_fail_before_execution() {
    let src = format!(
        "void main(){{float f=0.0;{} gl_FragColor=vec4(f);}}",
        "f+=1.0;".repeat(ir::MAX_REGS)
    );
    assert!(compile(&src, GL_FRAGMENT_SHADER).is_err());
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
                assert!(col[0] < base, "{col:?}");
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

mod forger_water {
    //! Execute the exact Forger water fragment program in the libgl interpreter.
    use super::{backend_sw, compile, forger, ir, tgsi, GL_FRAGMENT_SHADER};
    use std::cell::Cell;

    thread_local! {
        static READS: Cell<u32> = const { Cell::new(0) };
    }

    fn sample_map(unit: u32, u: f32, v: f32) -> [f32; 4] {
        if unit == 0 {
            return [0.; 4]; // clear sky
        }
        assert_eq!(unit, 1);
        assert!((0.0..1.0).contains(&u) && (0.0..1.0).contains(&v));
        READS.set(READS.get() + 1);
        // Red one-block bank in front of a taller green one. The old fixed
        // probes at 4.5 and 7 blocks missed the red bank entirely.
        let x = (u * 128.) as i32 - 64;
        match x {
            6 => [1., 0., 0., 70. / 255.],
            10 => [0., 1., 0., 88. / 255.],
            _ => {
                let d = x.abs_diff(6).min(x.abs_diff(10));
                [0., 0., 0., 33u32.saturating_sub(d) as f32 / 255.]
            }
        }
    }

    fn water(p: &ir::Program, offset: f32, sun: f32, dir: f32) -> ([f32; 4], u32) {
        let uniforms: Vec<_> = p
            .uniforms
            .iter()
            .map(|u| match u.name.as_str() {
                "uEye" => [-10., 66., 0., 0.],
                "uOffset" => [offset, -64., 0., 0.],
                "uTerrain" | "uBrightness" | "uSunColor" => [1.; 4],
                "uSunDir" => [dir * 0.9984, 0.056, 0., 0.],
                "uSunOpacity" => [sun; 4],
                "uSunSize" => [0.9985; 4],
                "uFog" => [100., 170., 0., 0.],
                "uSkyTop" | "uSkyHorizon" | "uSkyBottom" => [0.2, 0.4, 0.8, 0.],
                "uPhase" | "uClouds" => [0.; 4],
                name => panic!("missing test value for {name}"),
            })
            .collect();
        let input = [[0., 65., 0., 0.], [1.; 4], [10.; 4]];
        let mut exec = backend_sw::ShaderExec::new(p.num_regs, input.len());
        READS.set(0);
        exec.execute(p, &[], &uniforms, Some(&input), sample_map);
        assert!(exec.frag_color.iter().all(|c| c.is_finite()));
        (exec.frag_color, READS.get())
    }

    #[test]
    fn first_reflected_bank_occludes_the_sun_and_is_lit_from_the_front() {
        let p = compile(forger::FS_REFLECT, GL_FRAGMENT_SHADER).unwrap();
        let code = tgsi::compile(&p, false, 2, 0);
        assert_eq!(code.matches(": IF ").count(), 11);
        let (bank, reads) = water(&p, -64., 1., 1.);
        assert!((2..=5).contains(&reads), "{reads} samples, {bank:?}");
        assert!(bank[0] > bank[1] + 0.2, "{bank:?}");
        let (dark, _) = water(&p, -64., 0., 1.);
        assert_eq!(bank, dark, "no sun glint through the bank");
        let (lit, _) = water(&p, -64., 1., -1.);
        assert!(lit[0] > dark[0] + 0.2, "{lit:?} {dark:?}");
    }

    #[test]
    fn outside_the_map_reflects_the_sky_and_plain_water_does_not_trace() {
        let p = compile(forger::FS_REFLECT, GL_FRAGMENT_SHADER).unwrap();
        let (sky, reads) = water(&p, -140., 0., 1.);
        assert_eq!(reads, 1);
        assert!(sky[2] > sky[0], "{sky:?}");
        let (sun, _) = water(&p, -140., 1., 1.);
        assert!(sun[0] > sky[0] + 0.4, "{sun:?} {sky:?}");
        let plain = compile(forger::FS_WATER, GL_FRAGMENT_SHADER).unwrap();
        assert_eq!(water(&plain, -64., 1., 1.).1, 0);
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
