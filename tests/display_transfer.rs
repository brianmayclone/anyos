//! rustc --edition 2021 --test -O tests/display_transfer.rs -o build/display_transfer
#[path = "../kernel/src/drivers/gpu/damage.rs"]
mod damage;
#[allow(dead_code)]
#[path = "../system/compositor/compositor/src/compositor/rect.rs"]
mod rect;

use damage::{scanout_offset, Damage};
use rect::changed_pixels;

#[test]
fn distant_corners_stay_separate() {
    let mut batch = Damage::default();
    for _ in 0..15 {
        batch.add(0, 0, 8, 14, (1280, 800));
        batch.add(1272, 786, 8, 14, (1280, 800));
    }
    let pixels: u32 = batch.take().iter().map(|r| r.width() * r.height()).sum();
    assert_eq!(pixels, 224);
    assert!(batch.take().is_empty());
}

#[test]
fn clipped_overflow_cannot_wrap() {
    let mut batch = Damage::default();
    batch.add(u32::MAX, 0, 2, 7, (80, 80));
    batch.add(78, 75, u32::MAX, u32::MAX, (80, 80));
    batch.add(2, 2, 0, u32::MAX, (80, 80));
    let rects = batch.take();
    assert_eq!(rects.len(), 1);
    let r = rects[0];
    assert_eq!((r.x, r.y, r.width(), r.height()), (78, 75, 2, 5));
}

#[test]
fn fragmented_updates_keep_all_pixels_including_pitch_padding() {
    let (width, height, stride) = (127, 97, 131);
    let mut image = vec![0u32; stride * height];
    let mut displayed = image.clone();
    let mut seed = 0x75ab4f32u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        ((seed >> 8) as usize) % n
    };
    for count in [1, 2, 8, 9, 16, 63, 255, 256] {
        let mut batch = Damage::default();
        for n in 1..=count {
            let (x, y, w, h) = (next(width), next(height), next(8) + 1, next(16) + 1);
            for row in y..(y + h).min(height) {
                image[row * stride + x..row * stride + (x + w).min(width)].fill(n as u32);
            }
            batch.add(
                x as u32,
                y as u32,
                w as u32,
                h as u32,
                (width as u32, height as u32),
            );
        }
        let changes = batch.take();
        assert!(changes.len() <= 8);
        for r in changes {
            assert!(r.x + r.width() <= width as u32 && r.y + r.height() <= height as u32);
            let start = scanout_offset((stride * 4) as u32, r.x, r.y) as usize / 4;
            for dy in 0..r.height() as usize {
                let src = start + stride * dy;
                let dst = (r.y as usize + dy) * stride + r.x as usize;
                displayed[dst..dst + r.width() as usize]
                    .copy_from_slice(&image[src..src + r.width() as usize]);
            }
        }
        assert_eq!(image, displayed);
    }
}

#[test]
fn trimmed_damage_equals_exact_pixel_bounds() {
    let mut seed = 12345678u32;
    for w in [1usize, 2, 3, 7, 8, 15, 16, 23, 32, 63, 129, 640] {
        let h = 37;
        let old = vec![0xff001122; w * h];
        assert!(changed_pixels(&old, &old, w).is_none());
        for changes in 1..=48 {
            let mut image = old.clone();
            let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
            for _ in 0..changes {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let idx = ((seed >> 5) as usize) % image.len();
                image[idx] = 0x55001122; // only alpha differs
                l = l.min(idx % w);
                t = t.min(idx / w);
                r = r.max(idx % w + 1);
                b = b.max(idx / w + 1);
            }
            let delta = changed_pixels(&old, &image, w).unwrap();
            assert_eq!(
                (
                    delta.x as usize,
                    delta.y as usize,
                    delta.width as usize,
                    delta.height as usize
                ),
                (l, t, r - l, b - t)
            );
        }
    }
}

#[path = "../system/compositor/compositor/src/compositor/scanout.rs"]
mod scanout;

#[test]
fn rotated_damage_matches_full_scanout_without_touching_other_pixels() {
    // Includes non-square modes, clipping, pitch padding, and both page guards.
    for (width, height) in [(1u32, 7u32), (8, 1), (19, 13)] {
        let src: Vec<_> = (1..=width * height).collect();
        for rotation in 0..4 {
            let (w, h) = if rotation & 1 == 0 {
                (width, height)
            } else {
                (height, width)
            };
            let pitch = w + 3;
            for x in -2..=width as i32 {
                for y in -2..=height as i32 {
                    let damage = rect::Rect::new(x, y, 4, 3);
                    let mut expected = vec![0; (pitch * (h + 2)) as usize];
                    let mut got = expected.clone();
                    let update = unsafe {
                        scanout::copy_rotated_to_fb(
                            &src,
                            width,
                            height,
                            got.as_mut_ptr().add(pitch as usize),
                            pitch,
                            rotation,
                            damage,
                        )
                    };
                    for py in 0..h {
                        for px in 0..w {
                            // Reference inverse mapping, as used for mouse input.
                            let (lx, ly) = match rotation {
                                1 => (py, height - 1 - px),
                                2 => (width - 1 - px, height - 1 - py),
                                3 => (width - 1 - py, px),
                                _ => (px, py),
                            };
                            let touched = damage.contains(lx as i32, ly as i32);
                            assert_eq!(update.contains(px as i32, py as i32), touched);
                            if touched {
                                expected[((py + 1) * pitch + px) as usize] =
                                    src[(ly * width + lx) as usize];
                            }
                        }
                    }
                    assert_eq!(got, expected);
                }
            }
        }
    }
}

#[path = "../kernel/src/drivers/gpu/svga_fifo.rs"]
mod svga_fifo;

#[test]
fn svga_fifo_never_overruns_the_mapping_or_overtakes_stop() {
    use svga_fifo::{plan, Error};
    let (min, max) = (16, 104);
    for next in (min..max).step_by(4) {
        for stop in (min..max).step_by(4) {
            for words in 1..=(max - min) as usize / 4 {
                let mut pos = next;
                let mut full = false;
                for _ in 0..words {
                    pos = if pos + 4 == max { min } else { pos + 4 };
                    full |= pos == stop;
                }
                let actual = plan(max, min, max, next, stop, words);
                if full {
                    assert!(actual.is_err());
                } else {
                    assert_eq!(actual, Ok(pos));
                }
            }
        }
    }
    for (n, stop) in [(0, min), (min, max), (min + 1, min), (u32::MAX, 0)] {
        assert_eq!(plan(max, min, max, n, stop, 1), Err(Error::Invalid));
    }
    assert_eq!(plan(max, min, max + 4, min, min, 1), Err(Error::Invalid));
    assert_eq!(
        plan(max, min, max, min, min, usize::MAX),
        Err(Error::Invalid)
    );
    assert_eq!(plan(max, min, max, max - 4, min, 1), Err(Error::Busy));
}

#[test]
fn svga_3d_accepts_complete_batches_only() {
    let check = |words: &[u32]| svga_fifo::valid_3d(words, 1040, 1099);
    assert!(check(&[1040, 0, 1099, 8, 1, 2]));
    assert!(check(&[1050, 3, 0]));
    assert!(!check(&[]));
    assert!(!check(&[1040]));
    assert!(!check(&[1040, 0, 1100, 0]));
    assert!(!check(&[1040, 1]));
    assert!(!check(&[1040, u32::MAX, 1, 2]));
}
