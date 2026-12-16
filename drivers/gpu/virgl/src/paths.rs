//! An optional path-sampling entry point on the VirGL graphics context.
//! Compile once, then vary camera, materials and samples via constants.
use super::{
    abi::{PathUniforms, PATH_OBJECTS},
    *,
};
use alloc::string::String;
use core::fmt::Write;

const VS: &[u8] = b"VERT
DCL IN[0]
DCL OUT[0], POSITION
DCL OUT[1], GENERIC[0]
MOV OUT[0], IN[0]
MOV OUT[1], IN[0]
END
";

fn shader() -> String {
    let mut s = String::from("FRAG\nDCL IN[0], GENERIC[0], PERSPECTIVE\nDCL OUT[0], COLOR\n");
    writeln!(s, "DCL CONST[0..{}]", 3 + 2 * PATH_OBJECTS).unwrap();
    // Ray origin, direction, throughput and accumulated linear RGB.
    s.push_str(
        "DCL TEMP[0..11]
IMM FLT32 { 0.0, 1.0, 0.0005, 100000.0 }
IMM FLT32 { 2.0, 0.00000001, 0.0, 0.0 }
MOV TEMP[0], CONST[0]
MOV TEMP[1], IN[0].xyww
MUL TEMP[1].x, TEMP[1].xxxx, CONST[0].wwww
DP3 TEMP[4], TEMP[1], TEMP[1]
RSQ TEMP[4], TEMP[4].xxxx
MUL TEMP[1], TEMP[1], TEMP[4]
MOV TEMP[2], IMM[0].yyyy
MOV TEMP[3], IMM[0].xxxx
",
    );
    // Up to two bounces, then gather light on the final segment.
    for depth in 0..3 {
        s.push_str(
            "MOV TEMP[5], IMM[0].wwww
MOV TEMP[6], IMM[0].xxxx
MOV TEMP[7], CONST[1]
",
        );
        // Test the near root against the current closest positive root.
        for i in 0..PATH_OBJECTS {
            let center = 4 + 2 * i;
            let surface = center + 1;
            writeln!(
                s,
                "ADD TEMP[8], CONST[{center}], -TEMP[0]
DP3 TEMP[4].x, TEMP[8], TEMP[1]
DP3 TEMP[4].y, TEMP[8], TEMP[8]
ADD TEMP[4].y, TEMP[4].yyyy, -CONST[{center}].wwww
MAD TEMP[4].z, TEMP[4].xxxx, TEMP[4].xxxx, -TEMP[4].yyyy
MAX TEMP[4].w, TEMP[4].zzzz, IMM[0].xxxx
SQRT TEMP[4].w, TEMP[4].wwww
ADD TEMP[4].x, TEMP[4].xxxx, -TEMP[4].wwww
ADD TEMP[4].y, TEMP[4].xxxx, -IMM[0].zzzz
MIN TEMP[4].z, TEMP[4].zzzz, TEMP[4].yyyy
ADD TEMP[4].y, TEMP[5].xxxx, -TEMP[4].xxxx
MIN TEMP[4].z, TEMP[4].zzzz, TEMP[4].yyyy
MIN TEMP[4].z, TEMP[4].zzzz, CONST[{center}].wwww
CMP TEMP[5], TEMP[4].zzzz, TEMP[5], TEMP[4].xxxx
CMP TEMP[6], TEMP[4].zzzz, TEMP[6], CONST[{center}]
CMP TEMP[7], TEMP[4].zzzz, TEMP[7], CONST[{surface}]"
            )
            .unwrap();
        }
        // A miss selects the sky emitter. An emitter terminates this
        // path by zeroing throughput for all later segments.
        s.push_str(
            "MUL TEMP[2], TEMP[2], TEMP[7]
MAX TEMP[8], TEMP[7].wwww, IMM[0].xxxx
MAD TEMP[3], TEMP[2], TEMP[8], TEMP[3]
",
        );
        if depth == 2 {
            break;
        }
        // Hit point, unit normal, reflected direction. For a Lambertian
        // surface N + uniform_unit_vector gives cosine-weighted directions.
        writeln!(
            s,
            "ADD TEMP[8], IMM[0].yyyy, -TEMP[8]
MUL TEMP[2], TEMP[2], TEMP[8]
MAD TEMP[0], TEMP[1], TEMP[5], TEMP[0]
ADD TEMP[9], TEMP[0], -TEMP[6]
DP3 TEMP[8], TEMP[9], TEMP[9]
MAX TEMP[8], TEMP[8], IMM[1].yyyy
RSQ TEMP[8], TEMP[8].xxxx
MUL TEMP[9], TEMP[9], TEMP[8]
MAD TEMP[0], TEMP[9], IMM[0].zzzz, TEMP[0]
DP3 TEMP[8], TEMP[9], TEMP[1]
MUL TEMP[8], TEMP[8], IMM[1].xxxx
MAD TEMP[10], -TEMP[9], TEMP[8], TEMP[1]
ADD TEMP[11], TEMP[9], CONST[{}]
DP3 TEMP[8], TEMP[11], TEMP[11]
ADD TEMP[8], TEMP[8], -IMM[1].yyyy
CMP TEMP[11], TEMP[8], TEMP[9], TEMP[11]
CMP TEMP[1], TEMP[7].wwww, TEMP[10], TEMP[11]
DP3 TEMP[8], TEMP[1], TEMP[1]
MAX TEMP[8], TEMP[8], IMM[1].yyyy
RSQ TEMP[8], TEMP[8].xxxx
MUL TEMP[1], TEMP[1], TEMP[8]",
            depth + 2
        )
        .unwrap();
    }
    s.push_str("MOV TEMP[3].w, IMM[0].yyyy\nMOV OUT[0], TEMP[3]\nEND\n");
    s
}

/// # Safety
/// Caller owns an initialized graphics context and a readable PathUniforms.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn drv_trace_paths_v1(params: *const PathUniforms) -> u32 {
    if params.is_null() || state().color_format != PIPE_FORMAT_B8G8R8A8_UNORM {
        return u32::MAX;
    }
    let mut program = state().paths;
    if program == 0 {
        let source = shader();
        let vs = drv_create_shader(0, 0, VS.as_ptr(), VS.len() as u32);
        let fs = drv_create_shader(1, 0, source.as_ptr(), source.len() as u32);
        if vs == 0 || fs == 0 {
            return u32::MAX;
        }
        program = drv_link_program(vs, fs, 0);
        if program == 0 {
            return u32::MAX;
        }
        state().paths = program;
    }
    drv_use_program(program);
    drv_set_uniform_f32(0, (4 + 2 * PATH_OBJECTS) as u32, params.cast::<f32>());
    let vertices = [-1f32, 1., 1., 1., -1., -1., 1., -1.];
    let attribute = DrvAttrib {
        location: 0,
        components: 2,
        attr_type: 0x1406,
        offset: 0,
        normalized: 0,
    };
    drv_draw_arrays(5, 0, 4, vertices.as_ptr().cast(), 8, &attribute, 1);
    0
}
