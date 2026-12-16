//! rustc --edition 2021 --test tests/anyui_damage.rs -o build/anyui-damage
//! Verify that compositing a small patch has exactly the same local result
//! as drawing the entire widget and leaves every other pixel untouched.
#![allow(dead_code)]
extern crate alloc;
#[path = "../libs/libanyui/src/dpi.rs"]
mod dpi;
#[path = "../libs/librender/src/color.rs"]
mod color;
#[path = "../libs/libanyui/src/draw.rs"]
mod draw;
#[path = "../libs/libanyui/src/font_bitmap.rs"]
mod font_bitmap;
#[path = "../libs/librender/src/rect.rs"]
mod rect;
#[path = "../libs/librender/src/renderer.rs"]
mod renderer;
#[path = "../libs/librender/src/surface.rs"]
mod surface;
mod theme {
    pub fn scale_factor() -> u32 {
        100
    }
    pub fn with_alpha(c: u32, a: u8) -> u32 {
        (c & 0x00ffffff) | ((a as u32) << 24)
    }
}
mod syscall {
    pub fn dll_load(_: &[u8]) -> u64 {
        unreachable!()
    }
}

use draw::Surface;
use rect::Rect;

fn verify_patch(paint: impl Fn(&Surface)) {
    const BG: u32 = 0xffececec;
    let mut reference = vec![BG; 100 * 64];
    paint(&Surface::new(reference.as_mut_ptr(), 100, 64));
    assert!(reference.iter().any(|&p| p != BG));
    for patch in [
        Rect::new(0, 0, 12, 17),
        Rect::new(31, 28, 12, 5),
        Rect::new(84, 39, 22, 32),
        Rect::new(21, 8, 0, 12),
        Rect::new(-8, 10, 26, 22),
    ] {
        let mut pixels = vec![BG; reference.len()];
        let dest = Surface::new(pixels.as_mut_ptr(), 100, 64).with_clip(
            patch.x,
            patch.y,
            patch.width,
            patch.height,
        );
        paint(&dest);
        for (i, pixel) in pixels.iter().enumerate() {
            let (x, y) = ((i % 100) as i32, (i / 100) as i32);
            let expected = if patch.contains(x, y) {
                reference[i]
            } else {
                BG
            };
            assert_eq!(*pixel, expected, "patch {patch:?}, x={x}, y={y}");
        }
    }
}

#[test]
fn card_and_thumb_shadows_obey_damage() {
    verify_patch(|s| draw::draw_shadow_rounded_rect(s, 5, 6, 91, 49, 8, 0, 2, 6, 36));
    verify_patch(|s| draw::draw_shadow_rect(s, 5, 6, 91, 49, 0, 2, 6, 36));
    verify_patch(|s| draw::draw_shadow_oval(s, 48, 31, 43, 24, 0, 2, 6, 36));
}

#[test]
fn translucent_rounded_border_obeys_damage() {
    verify_patch(|s| {
        let mut surface = unsafe { surface::RenderSurface::from_raw(s.pixels, s.width, s.height) };
        renderer::Renderer::new(&mut surface).draw_rounded_rect_aa_clipped(
            Rect::new(5, 6, 91, 49),
            8,
            color::Color::from_u32(0x24ffffff),
            Rect::new(s.clip_x, s.clip_y, s.clip_w, s.clip_h),
        );
    });
}
