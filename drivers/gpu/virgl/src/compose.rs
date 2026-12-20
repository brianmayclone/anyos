//! Textured triangle strips in the same context and resource namespace as
//! the 3D driver. Each layer has a retained sampler view. All geometry and
//! draws for one damage region go into a single VirGL submission.
use super::{abi::*, *};

const VS: &[u8] = b"VERT
DCL IN[0]
DCL IN[1]
DCL OUT[0], POSITION
DCL OUT[1], GENERIC[0]
0: MOV OUT[0], IN[0]
1: MOV OUT[1], IN[1]
2: END
";
const FS: &[u8] = b"FRAG
DCL IN[0], GENERIC[0], PERSPECTIVE
DCL OUT[0], COLOR
DCL SAMP[0]
DCL SVIEW[0], 2D, FLOAT
0: TEX OUT[0], IN[0], SAMP[0], 2D
1: END
";

const MAX_VERTICES: u32 = 2048;
const MAX_STRIPS: u32 = 128;

// Snap the interpolated distance vector to integer pixel coordinates.
// The CPU bakes the caller's exact color-stop interpolation into the ramp.
const RADIAL: &[u8] = b"FRAG
DCL IN[0], GENERIC[0], PERSPECTIVE
DCL OUT[0], COLOR
DCL SAMP[0]
DCL SVIEW[0], 2D, FLOAT
DCL TEMP[0..1]
IMM FLT32 { 0.5, 0.000244140625, 0.0, 0.0 }
0: ADD TEMP[0], IN[0], IMM[0].xxxx
1: FLR TEMP[0], TEMP[0]
2: MOV TEMP[0].z, IMM[0].zzzz
3: DP3 TEMP[1], TEMP[0], TEMP[0]
4: SQRT TEMP[1], TEMP[1].xxxx
5: FLR TEMP[1], TEMP[1]
6: ADD TEMP[1], TEMP[1], IMM[0].xxxx
7: MUL TEMP[1].x, TEMP[1].xxxx, IMM[0].yyyy
8: MOV TEMP[1].y, IMM[0].xxxx
9: TEX OUT[0], TEMP[1], SAMP[0], 2D
10: END
";
const _: () = assert!(RAMP_SIZE == 4096);

#[unsafe(no_mangle)]
pub extern "C" fn drv_enable_paints_2d() -> u32 {
    if state().image_fs == 0 {
        return 0;
    }
    if state().radial_fs != 0 {
        return 1 | PAINT_FILTERED;
    }
    let shader = drv_create_shader(1, 0, RADIAL.as_ptr(), RADIAL.len() as u32);
    if shader == 0 {
        return 0;
    }
    let s = state();
    let blend = s.alloc_handle();
    let rt0 = 1 | (1 << 4) | (0x13 << 9) | (1 << 17) | (0x13 << 22) | (15 << 27);
    s.cmd
        .push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_BLEND, 11);
    s.cmd
        .words
        .extend_from_slice(&[blend, 0, 0, rt0, 0, 0, 0, 0, 0, 0, 0]);
    if s.cmd.submit() != 0 {
        return 0;
    }
    s.radial_fs = shader;
    s.premul_over = blend;
    1 | PAINT_FILTERED
}

#[unsafe(no_mangle)]
pub extern "C" fn drv_init_2d() -> u32 {
    let v = drv_create_shader(0, 0, VS.as_ptr(), VS.len() as u32);
    let f = drv_create_shader(1, 0, FS.as_ptr(), FS.len() as u32);
    if v == 0 || f == 0 {
        return 0;
    }
    drv_use_program(drv_link_program(v, f, 0));
    let s = state();
    s.image_fs = f;
    if !ensure_vbo(s, MAX_VERTICES * 16) {
        return 0;
    }
    s.source_over = s.next_handle;
    s.next_handle += 1;
    let cmd = &mut s.cmd;
    // Gallium ADD. Straight RGB uses SRC_ALPHA, output alpha uses ONE.
    // The destination factor is INV_SRC_ALPHA for all four components.
    const ONE: u32 = 1;
    const SRC_ALPHA: u32 = 3;
    const INV_SRC_ALPHA: u32 = 0x13;
    let rt0 = 1
        | (SRC_ALPHA << 4)
        | (INV_SRC_ALPHA << 9)
        | (ONE << 17)
        | (INV_SRC_ALPHA << 22)
        | (15 << 27);
    cmd.push_cmd(VIRGL_CCMD_CREATE_OBJECT, VIRGL_OBJECT_BLEND, 11);
    cmd.words
        .extend_from_slice(&[s.source_over, 0, 0, rt0, 0, 0, 0, 0, 0, 0, 0]);
    let attr = |location, offset| DrvAttrib {
        location,
        components: 2,
        attr_type: 0x1406,
        offset,
        normalized: 0,
    };
    setup_vertex_elements(s, &[attr(0, 0), attr(1, 8)]);
    let cmd = &mut s.cmd;
    cmd.push_cmd(VIRGL_CCMD_BIND_OBJECT, VIRGL_OBJECT_VERTEX_ELEMENTS, 1);
    cmd.push(s.ve_handle);
    cmd.push_cmd(VIRGL_CCMD_SET_VERTEX_BUFFERS, 0, 3);
    cmd.words.extend_from_slice(&[16, 0, s.vbo_res_id]);
    (cmd.submit() == 0) as u32
}

/// Input slices remain valid and immutable for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn drv_draw_2d(
    strips: *const Strip,
    num_strips: u32,
    vertices: *const Vertex,
    num_vertices: u32,
) -> u32 {
    if strips.is_null()
        || vertices.is_null()
        || !(1..=MAX_STRIPS).contains(&num_strips)
        || !(3..=MAX_VERTICES).contains(&num_vertices)
    {
        return 0;
    }
    let strips = slice::from_raw_parts(strips, num_strips as usize);
    let vertices = slice::from_raw_parts(vertices, num_vertices as usize);
    let s = state();
    if s.source_over == 0
        || strips.iter().any(|d| {
            d.count < 3
                || d.mode > MODE_FILTERED
                || (d.mode > MODE_COPY && s.radial_fs == 0)
                || d.count > num_vertices
                || d.first > num_vertices - d.count
                || !s
                    .tex_cache
                    .iter()
                    .any(|t| t.resource == d.texture && t.id != 0)
        })
    {
        return 0;
    }
    let cmd = &mut s.cmd;
    cmd.push_cmd(VIRGL_CCMD_RESOURCE_INLINE_WRITE, 0, 11 + num_vertices * 4);
    cmd.words
        .extend_from_slice(&[s.vbo_res_id, 0, 0, 0, 0, 0, 0, 0, num_vertices * 16, 1, 1]);
    for vertex in vertices {
        cmd.words.extend(vertex.map(f32::to_bits));
    }
    // A region without an opaque bottom layer starts with the desktop clear color.
    cmd.push_cmd(VIRGL_CCMD_CLEAR, 0, 8);
    let base = (30.0f32 / 255.0).to_bits();
    cmd.words
        .extend_from_slice(&[PIPE_CLEAR_COLOR, base, base, base, 1f32.to_bits(), 0, 0, 0]);
    let mut blend = 0;
    for d in strips {
        let next = match d.mode {
            MODE_COPY => s.blend_handle,
            MODE_PREMULTIPLIED | MODE_FILTERED => s.premul_over,
            _ => s.source_over,
        };
        let shader = if d.mode == MODE_RADIAL {
            s.radial_fs
        } else {
            s.image_fs
        };
        if s.current_fs != shader {
            cmd.push_cmd(VIRGL_CCMD_BIND_SHADER, 0, 2);
            cmd.push(shader);
            cmd.push(PIPE_SHADER_FRAGMENT);
            s.current_fs = shader;
        }
        if next != blend {
            cmd.push_cmd(VIRGL_CCMD_BIND_OBJECT, VIRGL_OBJECT_BLEND, 1);
            cmd.push(next);
            blend = next;
        }
        // Validation above ensures that each strip refers to a live texture.
        let texture = s
            .tex_cache
            .iter_mut()
            .find(|t| t.resource == d.texture)
            .unwrap();
        let view = texture.view(cmd, &mut s.next_handle);
        let sampler = if d.mode == MODE_FILTERED { 4 } else { 0 };
        s.samplers.bind(cmd, 0, view, s.sampler_states[sampler]);
        cmd.push_cmd(VIRGL_CCMD_DRAW_VBO, 0, 12);
        cmd.words.extend_from_slice(&[
            d.first,
            d.count,
            PIPE_PRIM_TRIANGLE_STRIP,
            0,
            1,
            0,
            0,
            0,
            0,
            d.first,
            d.first + d.count - 1,
            0,
        ]);
    }
    (cmd.submit() == 0) as u32
}

/// Optional transfer policy for retained textures. No driver state is changed.
#[unsafe(no_mangle)]
pub extern "C" fn drv_prefer_rect_2d(width: u32, height: u32, w: u32, h: u32) -> u32 {
    commands::prefer_rect(width, height, w, h) as u32
}

/// Queue an update immediately before the draw consuming this texture.
/// The caller keeps both buffers valid for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn drv_replace_rect_2d(
    handle: u32,
    pixels: *const u32,
    len: u32,
    rect: *const Update2d,
) -> u32 {
    if pixels.is_null() || rect.is_null() {
        return 0;
    }
    let r = &*rect;
    let s = state();
    if !r.valid(len as usize)
        || !s.tex_cache.iter().any(|t| {
            t.resource == handle && t.id != 0 && t.width == r.width && t.height == r.height
        })
    {
        return 0;
    }
    commands::inline_pixels(
        &mut s.cmd,
        handle,
        slice::from_raw_parts(pixels, len as usize),
        r,
    ) as u32
}
