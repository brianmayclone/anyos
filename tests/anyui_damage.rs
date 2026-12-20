//! rustc --edition 2021 --test tests/anyui_damage.rs -o build/anyui-damage
//! Verify that compositing a small patch has exactly the same local result
//! as drawing the entire widget and leaves every other pixel untouched.
#![allow(dead_code)]
extern crate alloc;
#[path = "../libs/libanyui/src/dpi.rs"]
mod dpi;
#[path = "../libs/librender/src/color.rs"]
mod color;
#[path = "../libs/libanyui/src/text_hit.rs"]
mod text_hit;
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

#[test]
fn login_ring_preserves_straight_alpha_on_blurred_overlay() {
    for dst in [0x00000000, 0x50090b19, 0xff29374b] {
        for a in 0..=255 {
            let src = (a << 24) | 0xffffff;
            let expected = color::Color::from_u32(src)
                .blend_over(color::Color::from_u32(dst))
                .to_u32();
            let mut out = [dst; 3];
            let surface = Surface::new(out.as_mut_ptr(), 3, 1);
            draw::blit_argb(&surface, 0, 0, 1, 1, &[src]);
            draw::blit_argb_scaled(&surface, 1, 0, 2, 1, 1, 1, &[src]);
            assert_eq!(out, [expected; 3]);
        }
    }
}

#[path = "../libs/librender/src/coverage.rs"]
mod circle_coverage;

#[test]
fn canvas_circles_match_full_coverage_even_when_clipped() {
    for r in [0, 1, 2, 4, 9, 15, 42, 63] {
        let d = r * 2 + 1;
        for fill in [false, true] {
            for (cx, cy) in [(65, 65), (0, 95), (126, -3)] {
                let mut pixels = vec![0u32; 132 * 132];
                draw::canvas_circle(&mut pixels, 132, cx, cy, r, 0xffffffff, fill);
                for y in 0..132 {
                    for x in 0..132 {
                        let samples = |side: i32| {
                            let (u, v) = (x - cx + side, y - cy + side);
                            if u < 0 || v < 0 || u > side * 2 || v > side * 2 {
                                0
                            } else {
                                circle_coverage::disc_samples(u, v, side * 2 + 1)
                            }
                        };
                        let cov = if d == 1 {
                            u32::from((x, y) == (cx, cy)) * 64
                        } else {
                            samples(r) - if fill { 0 } else { samples(r - 1) }
                        };
                        let expected = if cov == 0 {
                            0
                        } else {
                            ((cov * 255 + 32) / 64) << 24 | 0xffffff
                        };
                        assert_eq!(
                            pixels[(132 * y + x) as usize],
                            expected,
                            "r={r} x={x} y={y}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn padded_native_portrait_keeps_coverage_across_fractional_positions() {
    for percent in [125, 150, 175, 225] {
        let n = dpi::scale_size(109, percent);
        let mut src = vec![0; (n * n) as usize];
        draw::canvas_circle(
            &mut src,
            n,
            (n / 2) as i32,
            (n / 2) as i32,
            (n / 2 - 3) as i32,
            0xffffffff,
            false,
        );
        for pos in 0..4 {
            let (_, w) = dpi::span(pos, 109, percent);
            let mut out = vec![0; (n * n) as usize];
            let surface = Surface::new(out.as_mut_ptr(), n, n);
            draw::blit_argb_scaled(&surface, 0, 0, w, w, n, n, &src);
            assert_eq!(out, src, "scale={percent}, pos={pos}");
        }
    }
}
