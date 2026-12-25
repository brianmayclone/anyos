//! Textures of framebuffer objects on a graphics driver, with a mock driver.
#![allow(dead_code, static_mut_refs)]
extern crate self as libgpu;
#[path = "../../libs/libgpu/src/abi.rs"]
mod abi;
pub use abi::Update2d;
#[path = "../../libs/libgl/src/types.rs"]
mod types;
#[path = "../../libs/libgl/src/targets.rs"]
mod targets;

static mut USE_HW_BACKEND: bool = true;

mod drv_loader {
    pub struct GpuDrv {
        pub drv_target_create: Option<extern "C" fn(u32, u32, u32, u32, *const u32) -> u32>,
        pub drv_target_bind: Option<extern "C" fn(u32, u32) -> u32>,
        pub drv_replace_rect: Option<crate::abi::UpdateRect2d>,
        pub drv_write_level: Option<unsafe extern "C" fn(u32, u32, *const u32, u32, *const crate::Update2d) -> u32>,
    }
    pub static DRIVER: GpuDrv = GpuDrv {
        drv_target_create: Some(crate::create),
        drv_target_bind: Some(crate::bind),
        drv_replace_rect: Some(crate::replace),
        drv_write_level: Some(crate::write_level),
    };
    pub fn drv() -> Option<&'static GpuDrv> {
        Some(&DRIVER)
    }
}
mod texture {
    #[derive(Default)]
    pub struct GlTexture {
        pub internal_format: u32,
        pub half_float: bool,
        pub width: u32,
        pub height: u32,
        pub data: Vec<u32>,
    }
    impl GlTexture {
        /// Every level but the first is one row of two texels.
        pub fn level(&self, level: usize) -> Option<(&[u32], u32, u32)> {
            match level {
                0 => Some((&self.data, self.width, self.height)),
                1 => Some((&self.data[..2], 2, 1)),
                _ => None,
            }
        }
    }
}
mod state {
    pub struct Fbo {
        pub id: u32,
        pub color_tex: u32,
        pub depth_tex: u32,
        pub width: u32,
        pub height: u32,
    }
    pub struct Textures(pub Vec<crate::texture::GlTexture>);
    impl Textures {
        pub fn get(&self, id: u32) -> Option<&crate::texture::GlTexture> {
            self.0.get(id.checked_sub(1)? as usize)
        }
    }
    pub struct GlContext {
        pub shadow_pass_active: bool,
        pub bound_framebuffer: u32,
        pub fbos: Vec<Fbo>,
        pub textures: Textures,
    }
}

use std::cell::RefCell;
use texture::GlTexture;
thread_local! {
    /// Kind and first pixel of created textures, then replaced rectangles.
    static CALLS: RefCell<Vec<(u32, Option<u32>)>> = const { RefCell::new(Vec::new()) };
}
extern "C" fn create(id: u32, _: u32, _: u32, kind: u32, pixels: *const u32) -> u32 {
    CALLS.with_borrow_mut(|c| c.push((kind, unsafe { pixels.as_ref() }.copied())));
    id + 100
}
extern "C" fn bind(_: u32, _: u32) -> u32 {
    1
}
unsafe extern "C" fn replace(handle: u32, _: *const u32, len: u32, rect: *const Update2d) -> u32 {
    assert_eq!(handle, 101);
    unsafe { &*rect }.valid(len as usize) as u32
}

unsafe extern "C" fn write_level(id: u32, level: u32, _: *const u32, len: u32, rect: *const Update2d) -> u32 {
    assert_eq!((id, len), (1, if level == 0 { 16 } else { 2 }));
    unsafe { &*rect }.valid(len as usize) as u32
}

#[test]
fn levels_are_written_with_their_own_size() {
    let t = picture(4, 4);
    let drv = drv_loader::drv().unwrap();
    assert!(targets::write_level(drv, 1, &t, 0, [1, 1, 3, 3]));
    assert!(targets::write_level(drv, 1, &t, 1, [0, 0, 2, 1]));
    assert!(!targets::write_level(drv, 1, &t, 1, [0, 0, 2, 2]), "outside");
    assert!(!targets::write_level(drv, 1, &t, 2, [0, 0, 1, 1]), "no such level");
}

fn picture(width: u32, height: u32) -> GlTexture {
    GlTexture { width, height, internal_format: types::GL_RGBA, data: vec![7; (width * height) as usize], ..Default::default() }
}

#[test]
fn first_pixels_reach_the_driver_and_parts_are_replaced() {
    let t = picture(4, 4);
    let drv = drv_loader::drv().unwrap();
    assert_eq!(targets::resource(drv, 1, &t), 101);
    CALLS.with_borrow(|c| assert_eq!(c[0], (0, Some(7))));
    assert!(targets::replace(drv, 1, &t, [1, 1, 3, 3]));
    assert!(!targets::replace(drv, 1, &t, [2, 1, 3, 3]), "outside");
    let hdr = GlTexture { half_float: true, ..picture(4, 4) };
    assert!(!targets::replace(drv, 1, &hdr, [0, 0, 1, 1]), "no bytes into floats");
}

#[test]
fn framebuffers_follow_the_new_size_of_their_textures() {
    let depth = GlTexture { internal_format: types::GL_DEPTH_COMPONENT, data: Vec::new(), ..picture(4, 4) };
    let mut c = state::GlContext {
        shadow_pass_active: false,
        bound_framebuffer: 1,
        fbos: vec![state::Fbo { id: 1, color_tex: 1, depth_tex: 2, width: 4, height: 4 }],
        textures: state::Textures(vec![picture(4, 4), depth]),
    };
    assert!(targets::sync(&mut c));
    c.textures.0[0] = picture(8, 6);
    targets::resized(&mut c, 1, 8, 6);
    assert!(!targets::sync(&mut c), "colour and depth differ");
    (c.textures.0[1].width, c.textures.0[1].height) = (8, 6);
    targets::resized(&mut c, 2, 8, 6);
    assert!(targets::sync(&mut c));
    // An unrelated texture changes nothing.
    targets::resized(&mut c, 3, 1, 1);
    assert_eq!((c.fbos[0].width, c.fbos[0].height), (8, 6));
}
