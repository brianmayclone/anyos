//! Exercise the compositor's shader sources and libgpu's strip submission
//! through the host driver. Screen serializes access to its global context.
use super::*;

const VERTEX: &str = include_str!("../../../../../system/compositor/compositor/src/surface.vert");
const SURFACE: &str = include_str!("../../../../../system/compositor/compositor/src/surface.frag");
const GLASS: &str = include_str!("../../../../../system/compositor/compositor/src/glass.frag");
const QUAD: [Vertex; 4] = [
    [-1., 1., 0., 0.],
    [1., 1., 1., 0.],
    [-1., -1., 0., 1.],
    [1., -1., 1., 1.],
];

// Only the entries used by strips.rs. The host links these exports directly
// instead of loading the anyOS driver library.
pub(super) struct GpuDrv {
    pub spirv: bool,
    pub drv_bind_sampler_v2: Option<extern "C" fn(u32, u32, u32, u32, u32, u32) -> u32>,
    pub drv_set_blend_separate: Option<extern "C" fn(u32, u32, u32, u32, u32)>,
    pub drv_replace_rect: Option<libgpu::UpdateRect2d>,
    pub drv_create_shader: extern "C" fn(u32, u32, *const u8, u32) -> u32,
    pub drv_link_program: extern "C" fn(u32, u32, u32) -> u32,
    pub drv_set_viewport: extern "C" fn(u32, u32, u32, u32),
    pub drv_set_depth_test: extern "C" fn(u32, u32),
    pub drv_use_program: extern "C" fn(u32),
    pub drv_clear: extern "C" fn(u32, f32, f32, f32, f32, f32),
    pub drv_draw_arrays: extern "C" fn(u32, u32, u32, *const u8, u32, *const DrvAttrib, u32),
}

fn upload(key: u32, pixels: &[u32], width: u32, height: u32) -> u32 {
    assert_eq!(pixels.len(), (width * height) as usize);
    let handle = drv_upload_texture(
        key,
        pixels.as_ptr().cast(),
        width * height * 4,
        width,
        height,
    );
    assert_ne!(handle, 0);
    handle
}

#[test]
fn scaled_copy_replace_and_over() {
    let mut screen = Screen::new(4, 2);
    let drv = GpuDrv {
        spirv: true,
        drv_bind_sampler_v2: Some(drv_bind_sampler_v2),
        drv_set_blend_separate: Some(drv_set_blend_separate),
        drv_replace_rect: Some(drv_replace_rect_2d),
        drv_create_shader,
        drv_link_program,
        drv_set_viewport,
        drv_set_depth_test,
        drv_use_program,
        drv_clear,
        drv_draw_arrays,
    };
    let (vs, fs) = shaders(VERTEX, SURFACE);
    let scene = strips::Strips::new(drv, &vs, &fs).unwrap();
    let pixels = [RED, GREEN, BLUE, BLACK, BLACK, BLUE, GREEN, RED];
    let texture = upload(3, &pixels, 4, 2);
    let copy = Strip {
        texture,
        first: 0,
        count: 4,
        mode: MODE_COPY,
    };
    assert!(scene.draw(4, 2, &[copy], &QUAD));
    assert_eq!(screen.picture(), pixels);
    assert_eq!(drv_resize_2d_v1(0, 4), 0);
    assert_eq!(drv_resize_2d_v1(8, 0), 0);
    assert_eq!(drv_resize_2d_v1(8, 4), 1);
    (screen.0, screen.1) = (8, 4);
    assert!(scene.draw(8, 4, &[copy], &QUAD));
    for (i, pixel) in screen.picture().into_iter().enumerate() {
        assert_eq!(pixel, pixels[i / 16 * 4 + i % 8 / 2], "pixel {i}");
    }

    assert_eq!(drv_resize_2d_v1(4, 2), 1);
    (screen.0, screen.1) = (4, 2);
    let rect = Update2d {
        width: 4,
        height: 2,
        x: 1,
        y: 1,
        w: 2,
        h: 1,
    };
    let patch = [RED; 8];
    // SAFETY: the source covers the complete level including the rect.
    assert_ne!(
        unsafe { drv_replace_rect_2d(texture, patch.as_ptr(), 8, &rect) },
        0
    );
    assert!(scene.draw(4, 2, &[copy], &QUAD));
    let mut expected = pixels;
    expected[5..7].fill(RED);
    assert_eq!(screen.picture(), expected);
    assert_eq!(drv_resize_2d_v1(8, 4), 1);
    (screen.0, screen.1) = (8, 4);
    assert!(!strips::replace(
        scene.drv.drv_replace_rect,
        texture,
        &[BLUE; 7],
        4,
        2
    ));
    assert!(strips::replace(
        scene.drv.drv_replace_rect,
        texture,
        &[BLUE; 8],
        4,
        2
    ));
    let over = Strip {
        texture: upload(4, &[0x80ff0000], 1, 1),
        first: 4,
        count: 4,
        mode: MODE_OVER,
    };
    let mut right = QUAD;
    right[0][0] = 0.;
    right[2][0] = 0.;
    let vertices = [QUAD, right].concat();
    assert!(!scene.draw(8, 4, &[copy, over], &QUAD));
    assert!(scene.draw(8, 4, &[copy, over], &vertices));
    for (i, pixel) in screen.picture().into_iter().enumerate() {
        assert_eq!(
            pixel,
            if i % 8 < 4 { BLUE } else { 0xff80007f },
            "pixel {i}"
        );
    }
    assert!(scene.draw(8, 4, &[over], &vertices));
    assert_eq!(screen.at(0, 0), 0xff1e1e1e);
}

#[test]
fn glass_blends_both_inputs_top_down() {
    let screen = Screen::new(32, 32);
    let mut scene = [0xff202020; 32 * 32];
    let frost = scene;
    scene[512..].fill(0xffdddddd);
    drv_use_program(program(VERTEX, GLASS));
    drv_set_viewport(0, 0, 32, 32);
    drv_set_blend(0, 1, 0);
    drv_set_depth_test(0, 0x0207);
    drv_bind_sampler_filtered(0, upload(1, &scene, 32, 32), LINEAR, LINEAR);
    drv_bind_sampler_filtered(1, upload(2, &frost, 32, 32), LINEAR, LINEAR);
    let constants = [32., 32., 12., 0., 16., 16., 1., 0., 0.6, 0., 0., 0.];
    drv_set_uniform_f32(0, 3, constants.as_ptr());
    let attrs = [0, 1].map(|location| DrvAttrib {
        location,
        components: 2,
        attr_type: 0x1406,
        offset: location * 8,
        normalized: 0,
    });
    drv_draw_arrays(5, 0, 4, QUAD.as_ptr().cast(), 16, attrs.as_ptr(), 2);
    let out = screen.picture();
    assert!(out.iter().all(|pixel| pixel >> 24 == 255));
    let center = out[16 * 32 + 16] & 255;
    let upper = out[16] & 255;
    let lower = out[31 * 32 + 16] & 255;
    assert!((120..=180).contains(&center), "center {center}");
    assert!(lower > upper + 45, "upper {upper}, lower {lower}");
}
