//! Exercise the renderer in isolation. No WebView, layout, GUI or JS runtime.
use super::*;
use crate::renderer::DisplayList;
use core::hint::black_box;
use std::time::Instant;

pub(super) fn command([x, y, w, h]: [i32; 4], kind: DrawKind, opacity: u8) -> DrawCmd {
    DrawCmd {
        x,
        y,
        w,
        h,
        src_x: x,
        src_y: y,
        src_w: w,
        src_h: h,
        kind,
        clip: None,
        masks: Vec::new(),
        rounded_clips: Vec::new(),
        opacity,
        colors: None,
        rotation: None,
    }
}

fn checker(w: usize, h: usize, opaque: bool) -> Vec<u32> {
    (0..w * h)
        .map(|i| (i as u32).wrapping_mul(0x073ab43f) | if opaque { 0xff000000 } else { 0 })
        .collect()
}

fn rounded_image(radii: [i32; 4]) -> DrawKind {
    DrawKind::Image {
        src: "thumb".into(),
        radii,
        intrinsic_scale: [1000; 2],
        object_fit: crate::style::ObjectFit::Fill,
        object_position_x: 0,
        object_position_x_is_percent: false,
        object_position_y: 0,
        object_position_y_is_percent: false,
    }
}

// One tile from a long news feed. The cards cross both tile boundaries.
fn cards(tile: i32, images: &ImageCache, pass: &str) -> DisplayList {
    let mut list = DisplayList::new();
    for row in -1..2 {
        for col in 0..3 {
            let x = 14 + col * 422;
            let y = tile + 12 + row * 236;
            let rect = [x, y, 408, 222];
            let radii = [24, 14, 18, 8];
            if matches!(pass, "mixed" | "fill") {
                list.cmds.push(command(
                    rect,
                    DrawKind::RoundedRect {
                        color: 0xffe6eced,
                        radii,
                    },
                    255,
                ));
            }
            if matches!(pass, "mixed" | "border") {
                list.cmds.push(command(
                    rect,
                    DrawKind::RoundedBorder {
                        color: 0x9f4b597d,
                        radii,
                        widths: [1, 2, 1, 2],
                    },
                    255,
                ));
            }
            if matches!(pass, "mixed" | "image") {
                assert!(images.has_pixels_for("thumb"));
                list.cmds.push(command(
                    [x + 6, y + 6, 396, 158],
                    rounded_image([18, 10, 4, 4]),
                    255,
                ));
            }
            if matches!(pass, "mixed" | "fade") {
                let mut overlay = command(
                    rect,
                    DrawKind::RoundedRect {
                        color: 0xc13375b2,
                        radii,
                    },
                    121,
                );
                overlay.clip = Some((x + 3, y + 1, 396, 220));
                list.cmds.push(overlay);
            }
        }
    }
    list
}

#[test]
#[ignore = "release timing probe for isolated 1280x256 raster tiles"]
fn raster_card_timing() {
    let mut images = ImageCache::new();
    images.add("thumb".into(), checker(630, 302, true), 630, 302);
    let mut pixels = checker(1280, 256, false);
    for pass in ["fill", "border", "image", "fade", "mixed"] {
        let tile = 256 * 360;
        let mut list = cards(tile, &images, pass);
        let mut samples = Vec::new();
        const N: u32 = 16;
        for batch in 0..8 {
            let start = Instant::now();
            for frame in 0..N {
                pixels.fill(0xfffafafa);
                for cmd in &mut list.cmds {
                    if cmd.opacity < 255 {
                        cmd.opacity = 14 + (frame * 15) as u8;
                    }
                }
                list.rasterize_tile(&images, pixels.as_mut_ptr(), 1280, 256, tile, tile + 256);
                black_box(&pixels);
            }
            if batch > 0 {
                samples.push((start.elapsed() / N).as_nanos());
            }
        }
        samples.sort_unstable();
        let fingerprint = pixels
            .iter()
            .fold(0u64, |a, &p| a.wrapping_mul(1099511628211) ^ p as u64);
        std::println!(
            "raster pass={pass} ns/tile={} fingerprint={fingerprint:016x}",
            samples[samples.len() / 2]
        );
    }
}

// Independent scalar reference. Test all four corners by distance from the
// nearest pixel edge. In particular, do not call the span or blend kernels.
fn coverage(x: i32, y: i32, w: i32, h: i32, radii: [i32; 4]) -> u32 {
    if x < 0 || y < 0 || x >= w || y >= h {
        return 0;
    }
    // Samples count from the left and from the top. Opposite corners can
    // both reach a pixel.
    let corners = [(x, y, false, false), (w - 1 - x, y, true, false), (w - 1 - x, h - 1 - y, true, true), (x, h - 1 - y, false, true)];
    (0..64)
        .filter(|i| {
            corners.iter().zip(radii).all(|(&(dx, dy, right, low), radius)| {
                let (column, row) = (if right { 7 - i % 8 } else { i % 8 }, if low { 7 - i / 8 } else { i / 8 });
                let u = (radius - dx) * 16 - 2 * column - 1;
                let v = (radius - dy) * 16 - 2 * row - 1;
                dx >= radius || dy >= radius || u * u + v * v <= (radius * 16).pow(2)
            })
        })
        .count() as u32
}

#[test]
fn oversized_corners_shrink_by_a_common_share() {
    use super::spans::fit;
    for (radii, (w, h), fitted) in [
        ([10, 20, 30, 40], (100, 100), [10, 20, 30, 40]),
        ([100, 0, 0, 0], (100, 100), [100, 0, 0, 0]),
        ([20, 20, 0, 0], (90, 30), [20, 20, 0, 0]),
        ([999; 4], (80, 30), [15; 4]),
        ([60, 30, 0, 0], (60, 200), [40, 20, 0, 0]),
        ([100, 0, 100, 0], (100, 100), [100, 0, 100, 0]),
        ([-3, 5, 0, 0], (0, 10), [0; 4]),
    ] {
        assert_eq!(fit(radii, w, h), fitted, "{radii:?} in {w}x{h}");
    }
}

fn reference_pixel(fg: u32, bg: u32, opacity: u8) -> u32 {
    let a = fg >> 24;
    let scale = |n: u32| (n * opacity as u32 + 127) / 255;
    let alpha = scale(a);
    let inverse = 255 - alpha;
    let mut result = (alpha + (bg >> 24) * inverse / 255) << 24;
    for shift in [16, 8, 0] {
        let src = ((fg >> shift) & 255) * a;
        let dst = ((bg >> shift) & 255) * inverse;
        let channel = if opacity == 255 {
            (src + dst) / 255
        } else {
            // The unfused path first draws over transparent black.
            scale(src / 255) + dst / 255
        };
        result |= channel << shift;
    }
    result
}

#[test]
fn clipped_panels_and_borders_match_scalar_composition() {
    const WIDTH: usize = 39;
    const HEIGHT: usize = 29;
    const TOP: i32 = 360 * 256;
    let images = ImageCache::new();
    let mut list = DisplayList::new();
    let base = checker(WIDTH, HEIGHT + 1, false);
    let mut pixels = base.clone();
    let mut state = 0x1747293u32;
    let mut next = |limit: u32| {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state % limit) as i32
    };
    for trial in 0..2048 {
        pixels.copy_from_slice(&base);
        let x = next(39) - 19;
        let y = TOP + next(39) - 19;
        let w = 1 + next(49);
        let h = 1 + next(47);
        let color = next(u32::MAX) as u32 | if trial % 3 == 0 { 0xff000000 } else { 0 };
        let opacity = [0, 1, 2, 73, 125, 201, 253, 254, 255][trial % 9];
        let raw_radii = [0; 4].map(|_| next(34) - 3);
        let widths = [0; 4].map(|_| next(if trial % 7 == 0 { 41 } else { 7 }) - 1);
        let kind = match trial % 5 {
            0 => DrawKind::Rect { color },
            1 | 2 => DrawKind::RoundedRect {
                color,
                radii: raw_radii,
            },
            _ => DrawKind::RoundedBorder {
                color,
                radii: raw_radii,
                widths,
            },
        };
        let mut cmd = command([x, y, w, h], kind, opacity);
        let clip = if trial % 4 == 0 {
            (5, TOP + 1, 21, 17)
        } else {
            (-7, TOP - 9, 60, 54)
        };
        cmd.clip = Some(clip);
        list.cmds.clear();
        list.cmds.push(cmd);
        list.rasterize_tile(
            &images,
            pixels.as_mut_ptr(),
            WIDTH as u32,
            HEIGHT as u32,
            TOP,
            TOP + HEIGHT as i32,
        );
        let radii = if trial % 5 == 0 {
            [0; 4]
        } else {
            super::spans::fit(raw_radii, w, h)
        };
        let [top, right, bottom, left] = widths.map(|n| n.max(0));
        let inner = [
            radii[0] - left.max(top),
            radii[1] - right.max(top),
            radii[2] - right.max(bottom),
            radii[3] - left.max(bottom),
        ];
        for (i, &dst) in pixels.iter().enumerate() {
            let px = (i % WIDTH) as i32;
            let py = (i / WIDTH) as i32 + TOP;
            let visible = py < TOP + HEIGHT as i32
                && px >= clip.0
                && py >= clip.1
                && px < clip.0 + clip.2
                && py < clip.1 + clip.3;
            let inside = coverage(px - x, py - y, w, h, radii);
            let hole = if trial % 5 >= 3 {
                coverage(
                    px - x - left,
                    py - y - top,
                    w - left - right,
                    h - top - bottom,
                    inner,
                )
            } else {
                0
            };
            let n = inside.saturating_sub(hole);
            let expected = if visible && n > 0 {
                let alpha = ((color >> 24) * n + 32) / 64;
                reference_pixel((color & 0xffffff) | (alpha << 24), base[i], opacity)
            } else {
                base[i]
            };
            assert_eq!(dst, expected, "trial={trial} pixel=({px},{py})");
        }
    }
}

// The last step of a fade switches back to the unmasked path. The parent
// clip cuts off the real left corner, so its edge must stay straight.
#[test]
fn clipping_does_not_create_new_corners_at_the_end_of_a_fade() {
    let images = ImageCache::new();
    for opacity in [254, 255] {
        let mut pixels = vec![0; 32 * 24];
        let mut list = DisplayList::new();
        let mut cmd = command(
            [0, 0, 32, 24],
            DrawKind::RoundedRect {
                color: 0xffffffff,
                radii: [8; 4],
            },
            opacity,
        );
        cmd.clip = Some((10, 0, 22, 24));
        list.cmds.push(cmd);
        list.rasterize_tile(&images, pixels.as_mut_ptr(), 32, 24, 0, 24);
        assert_eq!(pixels[9], 0);
        assert_eq!(pixels[10] >> 24, opacity as u32);
        assert_eq!(pixels[31], 0);
    }
}

// Independent scalar reference, including transparent source texels.
fn filtered_reference(image: &crate::renderer::ImageEntry, x: i32, y: i32, w: i32, h: i32) -> u32 {
    let (sw, sh) = (image.width as i32, image.height as i32);
    let linear = sw <= 2 * w && sh <= 2 * h;
    let weights = |pos, src: i32, dst: i32| {
        if linear || src < dst {
            let at = ((pos as f64 + 0.5) * src as f64 / dst as f64 - 0.5)
                .clamp(0., (src - 1) as f64);
            let low = at as i32;
            let right = ((at - low as f64) * 256.).round() as u32;
            vec![(low, 256 - right), ((low + 1).min(src - 1), right)]
        } else {
            (0..src).filter_map(|i| {
                let overlap = ((i + 1) * dst).min((pos + 1) * src) - (i * dst).max(pos * src);
                (overlap > 0).then_some((i, overlap as u32))
            }).collect()
        }
    };
    let mut total = 0u64;
    let mut alpha = 0u64;
    let mut rgb = [0u64; 3];
    for (v, wy) in weights(y, sh, h) {
        for (u, wx) in weights(x, sw, w) {
            let p = image.pixels[(v * sw + u) as usize];
            let weight = (wx * wy) as u64;
            total += weight;
            let a = weight * (p >> 24) as u64;
            alpha += a;
            for (c, sum) in rgb.iter_mut().enumerate() {
                *sum += a * ((p >> (8 * c)) & 255) as u64;
            }
        }
    }
    if alpha == 0 { return 0; }
    let mut result = ((alpha + total / 2) / total) << 24;
    for (c, sum) in rgb.iter().enumerate() {
        result |= ((sum + alpha / 2) / alpha) << (8 * c);
    }
    result as u32
}

#[test]
fn cropped_images_preserve_all_four_corner_samples() {
    let (width, height) = (39, 29);
    for opaque in [false, true] {
        for (sw, sh, dw, dh) in [
            (37, 22, 37, 22),
            (11, 19, 37, 23),
            (74, 30, 31, 17),
            (5, 5, 1, 1),
        ] {
            let image = crate::renderer::ImageEntry::prepare(
                "crop".into(),
                checker(sw, sh, opaque),
                sw as u32,
                sh as u32,
            )
            .unwrap();
            for radii in [[0; 4], [7, 2, 9, 5], [99, 1, 24, 0], [1, 1, 1, 1]] {
                for (x, y) in [(-14, -3), (1, 4), (27, 1), (3, 21)] {
                    for clip in [
                        (2, 1, 31, 24),
                        (0, 0, 9, 12),
                        (21, 19, 8, 16),
                        (0, 0, 39, 29),
                    ] {
                        let base = checker(width, height + 1, false);
                        let mut pixels = base.clone();
                        blit_image_buf_clipped(
                            pixels.as_mut_ptr(),
                            width as u32,
                            height as u32,
                            x,
                            y,
                            dw,
                            dh,
                            clip,
                            radii,
                            &image,
                        );
                        for (i, &dst) in pixels.iter().enumerate() {
                            let px = (i % width) as i32;
                            let py = (i / width) as i32;
                            let mut expected = base[i];
                            if py < height as i32
                                && px >= clip.0
                                && py >= clip.1
                                && px < clip.0 + clip.2
                                && py < clip.1 + clip.3
                                && px >= x
                                && px < x + dw
                                && py >= y
                                && py < y + dh
                            {
                                let mut coverage = 0u32;
                                for (sx, sy) in [(25, 25), (25, 75), (75, 25), (75, 75)] {
                                    coverage += rounded_rect_sample_inside(
                                        px, py, sx, sy, x, y, dw, dh, super::spans::fit(radii, dw, dh),
                                    ) as u32;
                                }
                                let color = filtered_reference(&image, px - x, py - y, dw, dh);
                                let alpha = (color >> 24) * coverage / 4;
                                expected = reference_pixel(
                                    (color & 0x00ffffff) | (alpha << 24),
                                    base[i],
                                    255,
                                );
                            }
                            assert_eq!(
                                dst, expected,
                                "crop={clip:?} radii={radii:?} pixel=({px},{py})"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn scaled_photo_rows_preserve_partial_tiles_masks_and_resizes() {
    let source = checker(233, 217, true);
    let mut cache = ImageCache::new();
    cache.add("photo".into(), source.clone(), 233, 217);
    let mut reference = crate::renderer::ImageEntry::prepare(
        "uncached".into(), source, 233, 217,
    ).unwrap();
    reference.opaque = false;
    let photo = cache.get_ref("photo").unwrap();
    for (w, h, clip, radius) in [
        (80, 72, (0, 27, 96, 19), 2),
        (80, 72, (0, 0, 96, 96), 0),
        (80, 72, (0, 0, 96, 96), 13),
        (80, 72, (9, 6, 34, 50), 7),
        (72, 80, (0, 0, 96, 96), 5),
    ] {
        let paint = |image| {
            let mut out = checker(96, 96, false);
            blit_image_buf_clipped(out.as_mut_ptr(), 96, 96, 4, 3, w, h, clip, [radius; 4], image);
            out
        };
        assert_eq!(paint(photo), paint(&reference));
        assert!(photo.scaled_rows.borrow().is_some());
        assert!(reference.scaled_rows.borrow().is_none());
    }
    cache.add("photo".into(), vec![0xffffffff; 233 * 217], 233, 217);
    assert!(cache.get_ref("photo").unwrap().scaled_rows.borrow().is_none());
}
