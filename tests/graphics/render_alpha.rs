//! rustc --edition 2021 -O --test tests/graphics/render_alpha.rs -o build/render_alpha
#![allow(dead_code)]

#[path = "../../libs/librender/src/color.rs"]
mod color;
#[path = "../../libs/librender/src/rect.rs"]
mod rect;
#[path = "../../libs/librender/src/renderer.rs"]
mod renderer;
#[path = "../../libs/librender/src/surface.rs"]
mod surface;
use color::Color;

#[test]
fn straight_alpha_matches_source_over_for_every_alpha_pair() {
    for sa in 0..=255 {
        for da in 0..=255 {
            let src = Color::with_alpha(sa, 239, 7, 130);
            let dst = Color::with_alpha(da, 12, 150, 203);
            let got = src.blend_over(dst);
            if sa == 0 {
                assert_eq!(got, dst);
                continue;
            }
            if sa == 255 || da == 0 {
                assert_eq!(got, src);
                continue;
            }
            let s = sa as f64 / 255.0;
            let d = da as f64 / 255.0;
            let alpha = s + (1.0 - s) * d;
            assert_eq!(got.a, (alpha * 255.0).round() as u8);
            for (fg, bg, value) in [
                (src.r, dst.r, got.r),
                (src.g, dst.g, got.g),
                (src.b, dst.b, got.b),
            ] {
                let exact = (fg as f64 * s + bg as f64 * d * (1.0 - s)) / alpha;
                if da == 255 {
                    // Preserve existing, truncated opaque-destination arithmetic.
                    assert_eq!(
                        value as u32,
                        (fg as u32 * sa as u32 + bg as u32 * (255 - sa as u32)) / 255
                    );
                } else {
                    assert!((value as f64 - exact).abs() <= 0.5000001);
                }
            }
        }
    }
}

#[test]
fn popup_corner_coverage_survives_an_intermediate_transparent_surface() {
    const W: usize = 320;
    const H: usize = 240;
    let mut pixels = vec![0; W * H];
    let mut surface =
        unsafe { surface::RenderSurface::from_raw(pixels.as_mut_ptr(), W as u32, H as u32) };
    let edge = Color::new(218, 219, 224);
    renderer::Renderer::new(&mut surface).fill_rounded_rect_aa(
        rect::Rect::new(0, 0, W as u32, H as u32),
        14,
        edge,
    );
    assert_eq!(pixels[0], 0);
    assert_eq!(pixels[16], edge.to_u32());
    let mut partial = 0;
    for pixel in pixels {
        let c = Color::from_u32(pixel);
        if c.a == 0 {
            continue;
        }
        assert_eq!((c.r, c.g, c.b), (edge.r, edge.g, edge.b));
        if c.a < 255 {
            partial += 1;
        }
        let rendered = c.blend_over(Color::new(230, 180, 146));
        assert!(rendered.r >= 218 && rendered.g >= 180 && rendered.b >= 146);
    }
    assert!(
        partial > 40,
        "expected anti-aliased edges, got {partial} pixels"
    );
}
