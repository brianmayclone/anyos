// SPDX-License-Identifier: MIT
//! Wire-level tests for the indirect GLX server. A recording driver receives
//! the submitted matrices, vertices and indices. No graphics device is opened.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
extern crate self as libgpu;
use std::cell::{Cell, RefCell};
pub use std::println;

#[path = "../../bin/lxegui/src/x11/drawable.rs"]
mod drawable;
#[path = "../../bin/lxegui/src/x11/glx.rs"]
mod glx;
#[path = "../../bin/lxegui/src/x11/indirect.rs"]
mod indirect;
#[path = "../../bin/lxegui/src/x11/keyring.rs"]
mod keyring;
#[path = "../../bin/lxegui/src/x11/links.rs"]
mod links;
// What keyring.rs takes from libkeyring.
extern crate self as libkeyring;
#[path = "../../libs/libkeyring/src/records.rs"]
pub mod records;
#[path = "../../bin/lxegui/src/x11/protocol.rs"]
mod protocol;
#[path = "../../bin/lxegui/src/x11/shared.rs"]
mod shared;
#[path = "../../bin/lxegui/src/x11/shm.rs"]
mod shm;
#[path = "../../bin/lxegui/src/x11/xi.rs"]
mod xi;
use protocol::{id, put16, put32, word};
const VISUAL: u32 = 3;

thread_local! {
    static UPLOADS:RefCell<Vec<[f32;16]>>=const{RefCell::new(Vec::new())};
    static ELEMENTS:RefCell<Vec<u16>>=const{RefCell::new(Vec::new())};
    static DEVICE_READY: Cell<bool> = const { Cell::new(true) };
    static DEINITIALIZED: Cell<bool> = const { Cell::new(false) };
}

struct DrvAttrib {
    location: u32,
    components: u32,
    attr_type: u32,
    offset: u32,
    normalized: u32,
}
struct GpuDrv {
    drv_init: fn(u32, u32) -> u32,
    drv_deinit: fn(),
    drv_create_shader: fn(u32, u32, *const u8, u32) -> u32,
    drv_link_program: fn(u32, u32, u32) -> u32,
    drv_use_program: fn(u32),
    drv_set_uniform_mat4: fn(i32, *const f32),
    drv_set_depth_test: fn(u32, u32),
    drv_set_blend: fn(u32, u32, u32),
    drv_clear: fn(u32, f32, f32, f32, f32, f32),
    drv_resize: Option<fn(u32, u32) -> u32>,
    drv_readback: Option<fn(*mut u8, u32) -> i32>,
    drv_set_viewport: fn(u32, u32, u32, u32),
    drv_draw_arrays: fn(u32, u32, u32, *const u8, u32, *const DrvAttrib, u32),
    drv_draw_elements: fn(u32, u32, u32, *const u8, *const u8, u32, *const DrvAttrib, u32),
    drv_flush: fn(),
    drv_finish: fn(),
}
struct Adapter {
    isolated: bool,
}
impl Adapter {
    fn detect() -> Self {
        Self { isolated: true }
    }
    fn name(&self) -> &str {
        "test"
    }
    fn graphics(&self) -> Option<GpuDrv> {
        Some(GpuDrv {
            drv_init: |_, _| 1,
            drv_deinit: || DEINITIALIZED.set(true),
            drv_create_shader: |_, _, _, _| 1,
            drv_link_program: |_, _, _| 1,
            drv_use_program: |_| {},
            drv_set_uniform_mat4: |slot, m| {
                assert_eq!(slot, 0);
                // The ABI passes one 16-element column-major matrix, valid
                // until this callback returns.
                UPLOADS.with_borrow_mut(|u| u.push(unsafe { *m.cast::<[f32; 16]>() }));
            },
            drv_set_depth_test: |_, _| {},
            drv_set_blend: |_, _, _| {},
            drv_clear: |_, _, _, _, _, _| {},
            drv_resize: Some(|_, _| 1),
            drv_readback: Some(|dst, len| {
                assert_eq!(len, 64);
                // Emulate the 4x4 color probe at context creation.
                let color = if DEVICE_READY.get() {
                    0xffff0000
                } else {
                    0xff0000ff
                };
                unsafe { std::slice::from_raw_parts_mut(dst.cast::<u32>(), 16) }.fill(color);
                0
            }),
            drv_set_viewport: |_, _, _, _| {},
            drv_draw_arrays: |_, _, _, _, _, _, _| {},
            drv_draw_elements: |mode, n, kind, indices, _, stride, _, _| {
                assert_eq!((mode, kind, stride), (4, 0x1403, 32));
                let data = unsafe { std::slice::from_raw_parts(indices.cast::<u16>(), n as usize) };
                ELEMENTS.with_borrow_mut(|e| e.extend_from_slice(data));
            },
            drv_flush: || {},
            drv_finish: || {},
        })
    }
}

// The secondary backend must pass the same readback proof as the first.
struct Alternate(bool);
impl indirect::Device for Alternate {
    fn resize(&self, _: u32, _: u32) -> bool {
        unreachable!()
    }
    fn viewport(&self, _: u32, _: u32, _: u32, _: u32) {
        unreachable!()
    }
    fn depth(&self, _: bool) {
        unreachable!()
    }
    fn sync(&self, _: bool) {
        unreachable!()
    }
    fn draw(
        &self,
        _: u32,
        _: Option<[f32; 16]>,
        _: &[[f32; 8]],
        _: Option<&[u16]>,
    ) -> Result<(), u32> {
        unreachable!()
    }
    fn clear(&self, mask: u32, color: [f32; 4]) {
        assert_eq!((mask, color), (0x4000, [1., 0., 0., 1.]));
    }
    fn readback(&self, pixels: &mut [u32]) -> bool {
        pixels.fill(0xffff0000);
        if !self.0 {
            pixels[15] = 0;
        }
        true
    }
}

#[test]
fn failed_device_released_before_probing_the_fallback() {
    DEVICE_READY.set(false);
    for ready in [false, true] {
        DEINITIALIZED.set(false);
        let renderer = indirect::Renderer::open(|| {
            assert!(DEINITIALIZED.get());
            Some((Box::new(Alternate(ready)), "secondary".into()))
        });
        assert_eq!(renderer.is_some(), ready);
    }
    assert!(indirect::Renderer::open(|| None).is_none());
    DEVICE_READY.set(true);
}

struct Connection {
    renderer: indirect::Renderer,
    glx: glx::Glx,
    tree: drawable::Drawables,
}
impl Connection {
    fn open() -> Self {
        UPLOADS.with_borrow_mut(Vec::clear);
        ELEMENTS.with_borrow_mut(Vec::clear);
        let mut tree = drawable::Drawables::default();
        let mut window = [0; 32];
        window[0] = 1;
        put32(&mut window, 4, 0x200001);
        put32(&mut window, 8, 1);
        put16(&mut window, 16, 448);
        put16(&mut window, 18, 256);
        tree.create(&window).unwrap();
        let mut glx = glx::Glx::default();
        glx.indirect = Some(0x200002);
        let mut c = Self {
            renderer: indirect::Renderer::open(|| panic!("device passed the probe")).unwrap(),
            glx,
            tree,
        };
        let mut binding = [0; 12];
        put32(&mut binding, 0, 0x200001);
        put32(&mut binding, 4, 0x200002);
        let response = c.request(5, &binding).unwrap();
        assert_eq!(id(&response, 8), 1);
        c
    }
    fn request(&mut self, op: u8, data: &[u8]) -> Option<Vec<u8>> {
        assert!(indirect::handles(op));
        let mut packet = vec![glx::OPCODE, op, 0, 0];
        if op != 5 {
            packet.extend(1u32.to_le_bytes());
        }
        packet.extend(data);
        let words = packet.len() / 4;
        put16(&mut packet, 2, words as u16);
        self.renderer
            .request(73, &packet, &self.glx, &mut self.tree, &mut false)
    }
    fn render(&mut self, op: u16, args: &[u8]) {
        let mut b = vec![0; 4];
        put16(&mut b, 0, (4 + args.len()) as u16);
        put16(&mut b, 2, op);
        b.extend(args);
        assert!(self.request(1, &b).is_none());
    }
    fn error(&mut self) -> u32 {
        id(&self.request(115, &[]).unwrap(), 8)
    }
    fn query(&mut self, op: u8, param: u32) -> Vec<u8> {
        let r = self.request(op, &param.to_le_bytes()).unwrap();
        assert_eq!((r[0], word(&r, 2)), (1, 73));
        assert_eq!(r.len(), 32 + 4 * id(&r, 4) as usize);
        r
    }
    fn integer(&mut self, param: u32) -> u32 {
        let r = self.query(117, param);
        assert_eq!((id(&r, 12), r.len()), (1, 32));
        id(&r, 16)
    }
    fn mode(&mut self, mode: u32) {
        self.render(179, &mode.to_le_bytes());
    }
    fn matrix(&mut self, param: u32) -> [f64; 16] {
        let r = self.query(114, param);
        assert_eq!((id(&r, 12), r.len()), (16, 160));
        core::array::from_fn(|i| f64::from_le_bytes(r[32 + i * 8..40 + i * 8].try_into().unwrap()))
    }
    fn draw(&mut self, mode: u32, count: usize) {
        self.render(4, &mode.to_le_bytes());
        for _ in 0..count {
            self.render(66, &[0; 8]);
        }
        self.render(23, &[]);
    }
}
fn f32s(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|x| x.to_le_bytes()).collect()
}
fn f64s(values: &[f64]) -> Vec<u8> {
    values.iter().flat_map(|x| x.to_le_bytes()).collect()
}

#[test]
fn separate_stacks_check_depth_errors_and_preserve_the_top() {
    let mut c = Connection::open();
    assert_eq!(c.integer(0xba0), 0x1700);
    for (mode, depth, max, other) in [(0x1700, 0xba3, 0xd36, 0xba4), (0x1701, 0xba4, 0xd38, 0xba3)]
    {
        c.mode(mode);
        let limit = c.integer(max);
        assert_eq!(limit, if mode == 0x1700 { 32 } else { 8 });
        c.render(183, &[]);
        assert_eq!(c.error(), 0x504);
        assert_eq!(c.integer(depth), 1);
        for n in 1..limit {
            c.render(184, &[]);
            c.render(190, &f32s(&[1., 0., 0.]));
            assert_eq!(c.integer(depth), n + 1);
            assert_eq!(c.integer(other), 1);
        }
        c.render(184, &[]);
        c.mode(0x1702); // unsupported texture matrix must not overwrite the first error
        assert_eq!(c.error(), 0x503);
        assert_eq!(c.error(), 0);
        assert_eq!(c.integer(depth), limit);
        for n in (1..limit).rev() {
            assert_eq!(
                c.matrix(if mode == 0x1700 { 0xba6 } else { 0xba7 })[12],
                n as f64
            );
            c.render(183, &[]);
        }
        assert_eq!(c.integer(depth), 1);
        assert_eq!(c.error(), 0);
    }
}

fn clip(m: &[f32; 16], x: f32, y: f32, z: f32) -> [f32; 4] {
    [0, 1, 2, 3].map(|i| m[i] * x + m[i + 4] * y + m[i + 8] * z + m[i + 12])
}

#[test]
fn postmultiply_then_project_and_keep_the_same_uniform_until_the_next_change() {
    let mut c = Connection::open();
    c.mode(0x1701);
    c.render(182, &f64s(&[-2., 2., -1., 1., -1., 1.]));
    c.mode(0x1700);
    c.render(190, &f32s(&[1., 0., 0.]));
    c.render(186, &f32s(&[90., 0., 0., 2.]));
    c.render(188, &f32s(&[0.75, 1., 1.]));
    let m = c.query(116, 0xba6);
    assert_eq!((id(&m, 12), m.len()), (16, 96));
    assert_eq!(f32::from_bits(id(&m, 36)), 0.75);
    assert_eq!(f32::from_bits(id(&m, 48)), -1.);
    assert_eq!(f32::from_bits(id(&m, 80)), 1.);
    c.draw(4, 3);
    c.draw(4, 3);
    c.render(176, &[]);
    c.render(189, &f64s(&[-1., 0., 0.]));
    c.draw(7, 4);
    UPLOADS.with_borrow(|u| {
        assert_eq!(u.len(), 2);
        assert_eq!(clip(&u[0], -1., -0.5, 0.), [0.75, -0.75, 0., 1.]);
        assert_eq!(clip(&u[0], 1., -0.5, 0.), [0.75, 0.75, 0., 1.]);
        assert_eq!(clip(&u[0], 0., 0.5, 0.), [0.25, 0., 0., 1.]);
        assert_eq!(clip(&u[1], 0., 0., 0.), [-0.5, 0., 0., 1.]);
    });
    assert_eq!(c.error(), 0);
}

#[test]
fn perspective_keeps_clip_w_and_maps_the_near_and_far_planes() {
    let mut c = Connection::open();
    c.mode(0x1701);
    c.render(175, &f64s(&[-1., 3., -2., 2., 2., 10.]));
    c.draw(4, 3);
    UPLOADS.with_borrow(|u| {
        assert_eq!(clip(&u[0], -1., -2., -2.), [-2., -2., -2., 2.]);
        assert_eq!(clip(&u[0], 15., 10., -10.), [10., 10., 10., 10.]);
    });
    let before = c.matrix(0xba7);
    for args in [
        [0., 0., -2., 2., 1., 20.],
        [-1., 1., 1., 1., 2., 10.],
        [-1., 1., -2., 2., 0., 1.],
        [-1., 1., -2., 2., 1., 1.],
        [-1., 1., -2., 2., 1., -1.],
    ] {
        c.render(175, &f64s(&args));
        assert_eq!(c.error(), 0x501);
        assert_eq!(c.matrix(0xba7), before);
    }
}

#[test]
fn float_and_double_matrix_commands_read_unaligned_parameters_and_all_reply_widths() {
    let mut c = Connection::open();
    let mut m = c.matrix(0xba6);
    m[12] = 2.125;
    m[13] = -3.25;
    c.render(178, &f64s(&m));
    c.render(187, &f64s(&[2., 3., 4.]));
    let target = c.matrix(0xba6);
    assert_eq!(
        [target[0], target[5], target[10], target[12], target[13]],
        [2., 3., 4., 2.125, -3.25]
    );
    let mut scaling = target;
    scaling[12] = 0.;
    scaling[13] = 0.;
    c.render(177, &f32s(&m.map(|x| x as f32)));
    c.render(181, &f64s(&scaling));
    assert_eq!(c.matrix(0xba6), target);
    c.render(178, &f64s(&m));
    c.render(180, &f32s(&scaling.map(|x| x as f32)));
    assert_eq!(c.matrix(0xba6), target);
    let ints = c.query(117, 0xba6);
    assert_eq!(id(&ints, 80), 2);
    assert_eq!(id(&ints, 84) as i32, -3);
    let bools = c.query(112, 0xba6);
    assert_eq!((id(&bools, 12), bools.len()), (16, 48));
    assert_eq!(
        &bools[32..],
        &[1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 1, 1, 0, 1]
    );
    let double = c.query(114, 0xba0);
    assert_eq!(double.len(), 32);
    assert_eq!(
        f64::from_le_bytes(double[16..24].try_into().unwrap()),
        0x1700 as f64
    );
    assert_eq!(c.error(), 0);
}

#[test]
fn rotation_normalizes_an_arbitrary_axis_and_handles_negative_angles() {
    let mut c = Connection::open();
    for degrees in [
        -1080., -359., -225., -135., -45., 0., 15., 91., 315., 359., 725.,
    ] {
        c.render(176, &[]);
        c.render(185, &f64s(&[degrees, 0., 1e150, 0.]));
        let m = c.matrix(0xba6);
        let (s, cos) = degrees.to_radians().sin_cos();
        assert!(
            (m[0] - cos).abs() < 1e-12 && (m[2] + s).abs() < 1e-12,
            "{degrees}: {m:?}"
        );
        assert!((m[8] - s).abs() < 1e-12 && (m[10] - cos).abs() < 1e-12);
    }
    c.render(176, &[]);
    c.render(185, &f64s(&[120., 1., 1., 1.]));
    let m = c.matrix(0xba6);
    // 120 degrees around the body diagonal cycles the three axes.
    for i in [1, 6, 8] {
        assert!((m[i] - 1.).abs() < 1e-12);
    }
    assert_eq!(c.error(), 0);
}

#[test]
fn malformed_and_forbidden_commands_do_not_change_matrix_state() {
    let mut c = Connection::open();
    let matrix = c.matrix(0xba6);
    c.render(4, &4u32.to_le_bytes());
    c.render(190, &f32s(&[1., 2., 3.]));
    c.render(184, &[]);
    c.render(23, &[]);
    assert_eq!(c.error(), 0x502);
    assert_eq!(c.integer(0xba3), 1);
    c.mode(0x1702);
    assert_eq!(c.error(), 0x500);
    for (op, data) in [
        (186, vec![0; 12]),
        (177, vec![0; 60]),
        (185, vec![0; 16]),
        (184, vec![0; 4]),
    ] {
        c.render(op, &data);
        assert_eq!(c.error(), 0x502);
    }
    c.render(189, &f64s(&[f64::NAN, 0., 0.]));
    assert_eq!(c.error(), 0x501);
    c.render(182, &f64s(&[1., 1., 0., 1., -3., 3.]));
    assert_eq!(c.error(), 0x501);
    let bad_length = c.request(1, &[8, 0, 176, 0]).unwrap();
    assert_eq!(
        (bad_length[0], bad_length[1], word(&bad_length, 8)),
        (0, 16, 1)
    );
    assert_eq!(c.matrix(0xba6), matrix);
    assert_eq!(c.error(), 0);
}

#[test]
fn quads_reuse_the_index_prefix_and_ignore_an_incomplete_last_face() {
    let mut c = Connection::open();
    c.draw(7, 3);
    c.draw(7, 11);
    c.draw(7, 4);
    ELEMENTS.with_borrow(|e| {
        assert_eq!(
            &e[..],
            &[0, 1, 3, 1, 2, 3, 4, 5, 7, 5, 6, 7, 0, 1, 3, 1, 2, 3]
        )
    });
    assert_eq!(c.error(), 0);
}
