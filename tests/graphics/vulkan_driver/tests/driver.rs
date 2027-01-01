//! Draws with the driver the way libgl does and looks at the pictures.
use libgpu::{DrvAttrib, Strip, Update2d, UpdateRect2d, Vertex, MODE_COPY, MODE_OVER};
use composition::GpuDrv;
mod composition;
#[path = "../../../../libs/libgpu/src/device/strips.rs"]
mod strips;
use vulkan::*;

#[path = "../../../../libs/libgl/src/compiler/ast.rs"]
mod ast;
#[path = "../../../../libs/libgl/src/compiler/backend_spirv.rs"]
mod backend_spirv;
#[path = "../../../../libs/libgl/src/compiler/ir.rs"]
mod ir;
#[path = "../../../../libs/libgl/src/compiler/lexer.rs"]
mod lexer;
#[path = "../../../../libs/libgl/src/compiler/lower.rs"]
mod lower;
#[path = "../../../../libs/libgl/src/compiler/parser.rs"]
mod parser;
#[allow(dead_code)]
#[path = "../../../../libs/libgl/src/types.rs"]
mod types;
extern crate alloc;

#[path = "driver/mesh.rs"]
mod mesh;

const RED: u32 = 0xffff_0000;
const GREEN: u32 = 0xff00_ff00;
const BLUE: u32 = 0xff00_00ff;
const BLACK: u32 = 0xff00_0000;
const REPEAT: u32 = 0x2901;
const CLAMP: u32 = 0x812f;
const NEAREST: u32 = 0x2600;
const LINEAR: u32 = 0x2601;
const TRIANGLES: u32 = 4;

/// libgl has one driver at a time, and so has this process.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Screen(u32, u32, #[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

impl Screen {
    fn new(w: u32, h: u32) -> Self {
        let guard = ONE.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(drv_init(w, h), 1);
        Self(w, h, guard)
    }

    fn picture(&self) -> Vec<u32> {
        let mut out = vec![0u32; (self.0 * self.1) as usize];
        assert_eq!(drv_readback(out.as_mut_ptr().cast(), out.len() as u32 * 4), 0);
        out
    }

    /// The pixel at x from the left and y from the top.
    fn at(&self, x: u32, y: u32) -> u32 {
        self.picture()[(y * self.0 + x) as usize]
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        drv_deinit();
    }
}

fn shaders(vertex: &str, fragment: &str) -> (Vec<u32>, Vec<u32>) {
    let ir = |source, stage| lower::lower(&parser::parse(&lexer::tokenize(source).unwrap(), stage).unwrap(), stage).unwrap();
    let (vs, mut fs) = (ir(vertex, types::GL_VERTEX_SHADER), ir(fragment, types::GL_FRAGMENT_SHADER));
    assert!(ir::link_varyings(&vs, &mut fs, 8) && ir::link_fragment_uniforms(&vs, &mut fs, 128));
    (backend_spirv::compile(&vs, true), backend_spirv::compile(&fs, false))
}

fn program(vertex: &str, fragment: &str) -> u32 {
    let (vs, fs) = shaders(vertex, fragment);
    let make = |kind, words: &[u32]| {
        drv_create_shader(kind, 0, words.as_ptr().cast(), std::mem::size_of_val(words) as u32)
    };
    drv_link_program(make(0, &vs), make(1, &fs), 0)
}

const PLACE: &str = "attribute vec4 a; varying vec2 uv; void main() { gl_Position = vec4(a.xy, a.z, 1.0); uv = a.xy * 0.5 + 0.5; }";
const COLOR: &str = "uniform vec4 color; void main() { gl_FragColor = color; }";
const TEXTURE: &str = "uniform sampler2D t; varying vec2 uv; void main() { gl_FragColor = texture2D(t, uv); }";

fn uniform(values: [f32; 4]) {
    drv_set_uniform_f32(0, 1, values.as_ptr());
}

fn attributes() -> [DrvAttrib; 1] {
    [DrvAttrib { location: 0, components: 4, attr_type: 0x1406, offset: 0, normalized: 0 }]
}

/// A rectangle in the coordinates of OpenGL.
fn corners([x0, y0, x1, y1]: [f32; 4], z: f32) -> Vec<f32> {
    [[x0, y0], [x1, y0], [x1, y1], [x0, y0], [x1, y1], [x0, y1]].iter().flat_map(|[x, y]| [*x, *y, z, 0.0]).collect()
}

fn rectangle(area: [f32; 4], z: f32) {
    let data = corners(area, z);
    drv_draw_arrays(TRIANGLES, 0, 6, data.as_ptr().cast(), 16, attributes().as_ptr(), 1);
}

const ALL: [f32; 4] = [-1.0, -1.0, 1.0, 1.0];

#[test]
fn up_is_up_and_the_nearer_surface_wins() {
    let screen = Screen::new(64, 32);
    drv_use_program(program(PLACE, COLOR));
    drv_set_depth_test(1, 1);
    for _ in 0..5 {
        drv_clear(0x4100, 0.0, 0.0, 1.0, 1.0, 1.0);
        uniform([1.0, 0.0, 0.0, 1.0]);
        rectangle([-1.0, 0.0, 0.0, 1.0], 0.0);
        uniform([0.0, 1.0, 0.0, 1.0]);
        rectangle([-1.0, 0.0, 1.0, 1.0], 0.5);
        let all = screen.picture();
        let at = |x: usize, y: usize| all[y * 64 + x];
        assert_eq!([at(1, 1), at(31, 15), at(32, 1), at(1, 16)], [RED, RED, GREEN, BLUE]);
    }
    // Without a clear the picture stays, and a clear in the middle counts.
    drv_set_depth_test(0, 0);
    uniform([1.0, 0.0, 0.0, 1.0]);
    rectangle([0.0, -1.0, 1.0, 0.0], 0.0);
    assert_eq!([screen.at(1, 1), screen.at(40, 20)], [RED, RED]);
    rectangle(ALL, 0.0);
    drv_clear(0x4000, 0.0, 1.0, 0.0, 1.0, 1.0);
    assert_eq!(screen.at(5, 5), GREEN);
}

#[test]
fn faces_that_look_away_are_left_out() {
    let screen = Screen::new(16, 16);
    drv_use_program(program(PLACE, COLOR));
    uniform([0.0, 1.0, 0.0, 1.0]);
    // `rectangle` goes around against the clock, as seen with y up.
    for (faces, front, seen) in [(0, 0x901, true), (0x405, 0x901, true), (0x404, 0x901, false), (0x405, 0x900, false),
        (0x404, 0x900, true), (0x408, 0x901, false)] {
        drv_clear(0x4000, 0.0, 0.0, 0.0, 1.0, 1.0);
        drv_set_cull_v1(faces, front);
        rectangle(ALL, 0.0);
        assert_eq!(screen.at(8, 8) == GREEN, seen, "{faces:x} {front:x}");
    }
}

#[test]
fn meshes_indices_and_closed_lines() {
    let screen = Screen::new(32, 32);
    drv_use_program(program(PLACE, COLOR));
    uniform([0.0, 1.0, 0.0, 1.0]);
    let points = [[-0.5f32, -0.5, 0.0, 0.0], [0.5, -0.5, 0.0, 0.0], [0.5, 0.5, 0.0, 0.0], [-0.5, 0.5, 0.0, 0.0]];
    let bytes = |data: &[u8], f: extern "C" fn(*const u8, u32, u32) -> u32, step| f(data.as_ptr(), data.len() as u32, step);
    let raw: Vec<u8> = points.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
    let mesh = bytes(&raw, drv_upload_vbo, 16);
    let draw = |indices: u32, size: u32, offset: u32, mode, count| {
        drv_clear(0x4000, 0.0, 0.0, 0.0, 1.0, 1.0);
        drv_draw_indexed_vbo(mode, count, 3, mesh, 16, indices, size, offset, attributes().as_ptr(), 1);
        screen.picture()
    };
    let order = [9u8, 0, 1, 2, 0, 2, 3];
    let small = bytes(&order, drv_upload_ibo, 1);
    let two: Vec<u8> = order.iter().flat_map(|i| (*i as u16).to_le_bytes()).collect();
    let four: Vec<u8> = order.iter().flat_map(|i| (*i as u32).to_le_bytes()).collect();
    for (indices, size) in [(small, 1), (bytes(&two, drv_upload_ibo, 2), 2), (bytes(&four, drv_upload_ibo, 4), 4)] {
        let all = draw(indices, size, size, TRIANGLES, 6);
        assert_eq!((all[16 * 32 + 16], all[0], all.iter().filter(|p| **p == GREEN).count()), (GREEN, BLACK, 256));
        // The four sides, also the one from the last corner to the first.
        let ring = bytes(&[0, 1, 2, 3], drv_upload_ibo, 1);
        let all = draw(ring, 1, 0, 2, 4);
        let line = |x: usize, y: usize| (0..3).any(|d| all[(y + d - 1) * 32 + x] == GREEN || all[y * 32 + x + d - 1] == GREEN);
        assert!(line(16, 8) && line(16, 24) && line(8, 16) && line(24, 16) && all[16 * 32 + 16] == BLACK);
        drv_destroy_vbo(ring);
    }
    // Replaced over and over, as for things that move.
    for i in 0..200u32 {
        let new = bytes(&raw.repeat(1 + i as usize * 50), drv_upload_vbo, 16);
        drv_draw_vbo(6, 0, 4, new, 16, attributes().as_ptr(), 1);
        drv_destroy_vbo(new);
        if i % 40 == 0 {
            assert_eq!(screen.at(16, 16), GREEN);
        }
    }
    drv_clear(0x4000, 0.0, 0.0, 0.0, 1.0, 1.0);
    drv_draw_elements(TRIANGLES, 6, 0x1401, order[1..].as_ptr(), raw.as_ptr(), 16, attributes().as_ptr(), 1);
    drv_draw_arrays(2, 0, 4, raw.as_ptr(), 16, attributes().as_ptr(), 1);
    drv_draw_arrays(0, 0, 4, raw.as_ptr(), 16, attributes().as_ptr(), 1);
    assert_eq!(screen.at(16, 16), GREEN);
}

fn bind(slot: u32, resource: u32, filter: u32, wrap: u32) {
    assert!(resource != 0);
    assert_eq!(drv_bind_sampler_v2(slot, resource, filter, filter, wrap, wrap), 1);
}

#[test]
fn textures_change_between_and_within_pictures() {
    let screen = Screen::new(16, 16);
    let show = program(PLACE, TEXTURE);
    drv_use_program(show);
    let mut texels = [RED, GREEN, BLUE, BLACK];
    let upload = |texels: &[u32; 4]| drv_upload_texture(7, texels.as_ptr().cast(), 16, 2, 2);
    let texture = upload(&texels);
    assert_eq!(texture, upload(&texels));
    bind(0, texture, NEAREST, CLAMP);
    drv_clear(0x4000, 0.0, 0.0, 0.0, 1.0, 1.0);
    rectangle(ALL, 0.0);
    // The first row of a texture is at v = 0, which is at the bottom here.
    assert_eq!([screen.at(1, 14), screen.at(14, 14), screen.at(1, 1)], [RED, GREEN, BLUE]);
    // One part after a draw of the same picture: the draw before keeps the old.
    rectangle([-1.0, -1.0, 0.0, 1.0], 0.0);
    texels[1] = BLUE;
    let one = Update2d { width: 2, height: 2, x: 1, y: 0, w: 1, h: 1 };
    assert_eq!(unsafe { drv_write_level_v1(7, 0, texels.as_ptr(), 4, &one) }, 1);
    bind(0, texture, NEAREST, CLAMP);
    rectangle([0.0, -1.0, 1.0, 1.0], 0.0);
    assert_eq!([screen.at(1, 14), screen.at(14, 14)], [RED, BLUE]);
    // Another texture under the same name.
    for color in [RED, GREEN, BLUE] {
        drv_release_texture(7);
        let texture = upload(&[color; 4]);
        bind(0, texture, LINEAR, REPEAT);
        rectangle(ALL, 0.0);
    }
    assert_eq!(screen.at(8, 8), BLUE);
    // Smaller levels: 4 by 4 texels on 16 pixels take level 0, repeated often the last.
    let levels = [vec![RED; 256 * 256], vec![GREEN; 128 * 128], vec![BLUE; 64 * 64], vec![BLACK; 32 * 32]];
    let at: Vec<*const u32> = levels.iter().map(|l| l.as_ptr()).collect();
    let texture = drv_upload_mips_v1(9, at.as_ptr(), 4, 256, 256);
    assert_eq!(drv_bind_sampler_v2(0, texture, 0x2700, NEAREST, REPEAT, REPEAT), 1);
    rectangle(ALL, 0.0);
    assert_eq!(screen.at(8, 8), BLACK);
    assert_eq!(drv_bind_sampler_v2(0, texture, NEAREST, NEAREST, REPEAT, REPEAT), 1);
    rectangle(ALL, 0.0);
    assert_eq!(screen.at(8, 8), RED);
    assert_eq!(drv_bind_sampler_v2(0, texture, 0x2703, LINEAR, 0x8370, 0x8370), 1);
    rectangle(ALL, 0.0);
    assert_ne!(screen.at(8, 8), RED);
}

#[test]
fn large_textures_arrive_in_strips() {
    let screen = Screen::new(16, 16);
    drv_use_program(program(PLACE, TEXTURE));
    const SIDE: u32 = 4096;
    let mut texels = vec![GREEN; (SIDE * SIDE) as usize];
    texels[..SIDE as usize].fill(RED);
    texels[((SIDE - 1) * SIDE) as usize..].fill(BLUE);
    let texture = drv_upload_texture(8, texels.as_ptr().cast(), SIDE * SIDE * 4, SIDE, SIDE);
    // One texel each: the bottom row of the picture is close to row 0.
    let strip = |from: f32| {
        bind(0, texture, NEAREST, REPEAT);
        rectangle(ALL, 0.0);
        let data = corners([-1.0, from, 1.0, from + 0.25], 0.0);
        drv_draw_arrays(TRIANGLES, 0, 6, data.as_ptr().cast(), 16, attributes().as_ptr(), 1);
    };
    strip(0.0);
    assert_eq!([screen.at(8, 8), screen.at(3, 2)], [GREEN; 2]);
    texels.fill(BLUE);
    let all = Update2d { width: SIDE, height: SIDE, x: 0, y: 0, w: SIDE, h: SIDE };
    assert_eq!(unsafe { drv_write_level_v1(8, 0, texels.as_ptr(), texels.len() as u32, &all) }, 1);
    strip(0.0);
    assert_eq!([screen.at(8, 8), screen.at(3, 2)], [BLUE; 2]);
}

#[test]
fn a_texture_is_drawn_into_and_then_shown() {
    let screen = Screen::new(16, 16);
    let (plain, show) = (program(PLACE, COLOR), program(PLACE, TEXTURE));
    for (color, depth, kind) in [(1, 2, 0), (3, 4, 1)] {
        for turn in 0..4 {
            let targets = (drv_target_create_v1(color, 32, 32, kind, std::ptr::null()), drv_target_create_v1(depth, 32, 32, 2, std::ptr::null()));
            assert!(targets.0 != 0 && targets.1 != 0);
            assert_eq!(drv_target_bind_v1(color, depth), 1);
            drv_set_viewport(0, 0, 32, 32);
            drv_clear(0x4100, 0.0, 0.0, 1.0, 1.0, 1.0);
            drv_use_program(plain);
            drv_set_depth_test(1, 1);
            uniform([0.0, 1.0, 0.0, 1.0]);
            rectangle([-1.0, 0.0, 1.0, 1.0], 0.5);
            assert_eq!(drv_bind_sampler_v2(0, targets.0, LINEAR, LINEAR, CLAMP, CLAMP), 0);
            assert_eq!(drv_target_bind_v1(0, 0), 1);
            drv_set_viewport(0, 0, 16, 16);
            drv_set_depth_test(0, 0);
            drv_use_program(show);
            bind(0, targets.0, LINEAR, CLAMP);
            drv_clear(0x4000, 0.0, 0.0, 0.0, 1.0, 1.0);
            rectangle([-1.0, -1.0, 0.0, 1.0], 0.0);
            // The top of what was drawn is the first row, v = 0, so it is at the bottom.
            bind(0, targets.1, NEAREST, CLAMP);
            rectangle([0.0, -1.0, 1.0, 1.0], 0.0);
            let all = screen.picture();
            assert_eq!([all[14 * 16 + 1], all[16 + 1]], [GREEN, BLUE], "{turn}");
            // The depth: 0.75 for z = 0.5, and what was cleared is white.
            let near = all[14 * 16 + 14] & 255;
            assert!((190..193).contains(&near) && all[16 + 14] == 0xffff_ffff, "{near}");
            if turn == 2 {
                drv_release_texture(color);
                drv_release_texture(depth);
            }
        }
    }
    // Only cleared, never drawn into, and a part replaced from the program.
    let target = drv_target_create_v1(5, 4, 4, 0, [BLUE; 16].as_ptr());
    drv_target_bind_v1(5, 0);
    drv_clear(0x4000, 1.0, 0.0, 0.0, 1.0, 1.0);
    let part = Update2d { width: 4, height: 4, x: 0, y: 0, w: 2, h: 4 };
    assert_eq!(unsafe { drv_replace_rect_2d(target, [GREEN; 16].as_ptr(), 16, &part) }, 1);
    drv_target_bind_v1(0, 0);
    bind(0, target, NEAREST, CLAMP);
    rectangle(ALL, 0.0);
    assert_eq!([screen.at(1, 8), screen.at(14, 8)], [GREEN, RED]);
    drv_target_bind_v1(5, 0);
    drv_release_texture(5);
    rectangle(ALL, 0.0);
    screen.picture();
}

#[test]
fn the_shadow_map_holds_the_depth() {
    let screen = Screen::new(16, 16);
    let (plain, show) = (program(PLACE, COLOR), program(PLACE, TEXTURE));
    for size in [64, 64, 128] {
        assert_eq!(drv_shadow_begin(size, size), 1);
        assert_eq!(drv_target_bind_v1(0, 0), 0);
        drv_use_program(plain);
        drv_set_depth_test(1, 1);
        rectangle([-1.0, -1.0, 0.0, 1.0], 0.0);
        drv_shadow_end();
        drv_use_program(show);
        drv_set_depth_test(0, 0);
        drv_shadow_bind(0);
        rectangle(ALL, 0.0);
        assert!((127..129).contains(&(screen.at(2, 8) & 255)));
        assert_eq!(screen.at(13, 8), 0xffff_ffff);
    }
}

#[test]
fn colors_mix_and_the_window_changes_its_size() {
    let mut screen = Screen::new(16, 16);
    drv_use_program(program(PLACE, COLOR));
    for size in [16, 40, 16, 300] {
        assert_eq!(drv_resize(size, size), 1);
        (screen.0, screen.1) = (size, size);
        drv_set_viewport(0, 0, size, size);
        drv_clear(0x4000, 0.0, 0.0, 1.0, 1.0, 1.0);
        drv_set_blend_separate(1, 0x302, 0x303, 1, 0x303);
        uniform([1.0, 0.0, 0.0, 0.5]);
        rectangle(ALL, 0.0);
        drv_set_blend_separate(0, 0, 0, 0, 0);
        let got = screen.at(8, 8);
        assert!((got >> 16 & 255).abs_diff(128) < 2 && (got & 255).abs_diff(127) < 2 && got >> 24 == 255, "{got:x}");
    }
}

/// Nothing shines through the window, whatever a program writes, and the
/// driver hands out its picture without a copy.
#[test]
fn the_window_is_opaque() {
    let screen = Screen::new(16, 16);
    drv_use_program(program(PLACE, COLOR));
    drv_set_viewport(0, 0, 16, 16);
    for late in [false, true] {
        if late {
            // Within a pass, a clear takes another way.
            uniform([0.0; 4]);
            rectangle(ALL, 0.0);
        }
        drv_clear(0x4000, 0.0, 0.0, 1.0, 0.0, 1.0);
        assert_eq!(screen.at(8, 8), 0xff00_00ff);
        drv_clear(0x4000, 0.0, 0.0, 1.0, 0.25, 1.0);
        uniform([1.0, 0.0, 0.0, 0.0]);
        rectangle([-1.0, -1.0, 0.0, 1.0], 0.0);
        // Alpha of the target counts as 1: blue stays, green comes on top.
        drv_set_blend_separate(1, 0x304, 0x304, 0, 0);
        uniform([0.0, 1.0, 0.0, 0.0]);
        rectangle([0.0, -1.0, 1.0, 1.0], 0.0);
        drv_set_blend_separate(0, 0, 0, 0, 0);
        assert!(drv_picture_v1(15 * 16 * 4).is_null());
        let first = drv_picture_v1(16 * 16 * 4) as *const u32;
        assert!(!first.is_null());
        let first = unsafe { std::slice::from_raw_parts(first, 256) };
        assert_eq!((first[8 * 16 + 4], first[8 * 16 + 12]), (0xffff_0000, 0xff00_ffff));
        // It stays as it is while the next one is drawn.
        drv_clear(0x4000, 0.0, 1.0, 0.0, 1.0, 1.0);
        assert_eq!(screen.at(4, 8), 0xff00_ff00);
        assert_eq!(first[8 * 16 + 4], 0xffff_0000);
    }
}

#[test]
fn stored_textures_show_their_complete_levels() {
    let screen = Screen::new(16, 16);
    let formats = drv_stored_formats_v1();
    drv_use_program(program(PLACE, TEXTURE));
    let write = |name, kind, size: [u32; 3], level, area: [u32; 6], data: &[u8]| unsafe {
        drv_write_stored_v1(name, kind, &size, level, &area, data.as_ptr(), data.len() as u32)
    };
    if formats & 1 != 0 {
        // A block of one color: both ends green in 5:6:5.
        let block = [0xe0, 0x07, 0xe0, 0x07, 0, 0, 0, 0];
        let texture = write(20, 1, [8, 8, 0], 0, [0, 0, 0, 8, 8, 1], &block.repeat(4));
        bind(0, texture, 0x2703, REPEAT);
        rectangle(ALL, 0.0);
        assert_eq!(screen.at(8, 8), GREEN);
        for level in 1..4u32 {
            assert_eq!(texture, write(20, 1, [8, 8, 0], level, [0, 0, 0, 8 >> level, 8 >> level, 1], &block));
            bind(0, texture, 0x2703, REPEAT);
            rectangle(ALL, 0.0);
        }
        assert_eq!(screen.at(8, 8), GREEN);
        // Too wide, and not on the edge of a block.
        assert_eq!(write(20, 1, [8, 8, 0], 0, [0, 0, 0, 12, 8, 1], &block.repeat(6)), 0);
        assert_eq!(write(20, 1, [8, 8, 0], 0, [2, 0, 0, 4, 4, 1], &block), 0);
    }
    if formats & 32 != 0 {
        let lines = "attribute vec4 a; varying vec2 uv; void main() { gl_Position = a; uv = a.xy; }";
        drv_use_program(program(lines, "uniform sampler2DArray t; varying vec2 uv;
            void main() { gl_FragColor = texture2DArray(t, vec3(uv, 1.0)); }"));
        let layers: Vec<u8> = [[255u8, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]].iter().flat_map(|c| c.repeat(16)).collect();
        let texture = write(21, 32, [4, 4, 3], 0, [0, 0, 0, 4, 4, 3], &layers);
        bind(0, texture, NEAREST, REPEAT);
        let mut data = corners(ALL, 0.0);
        data.chunks_exact_mut(4).for_each(|c| c[3] = 1.0);
        drv_draw_arrays(TRIANGLES, 0, 6, data.as_ptr().cast(), 16, attributes().as_ptr(), 1);
        assert_eq!(screen.at(8, 8), GREEN);
    }
}

/// This test runs on the processor, so a start that wants a card has to fail,
/// and the next one without that wish has to work.
#[test]
fn a_start_can_insist_on_a_card() {
    let guard = ONE.lock().unwrap_or_else(|e| e.into_inner());
    drv_only_card_v1(1);
    let started = drv_init(16, 16);
    drv_only_card_v1(0);
    assert_eq!(started, 0);
    drop(guard);
    let _screen = Screen::new(16, 16);
    let mut bdf = 7;
    assert_eq!(unsafe { drv_card_v1(&mut bdf) }, 0, "the processor is no card");
    assert_eq!(bdf, 7);
}
