// SPDX-License-Identifier: MIT
#![cfg(feature = "host")]

use libfont::{font_caption_center, font_draw_string_buf, font_init, font_set_subpixel};

// Separate process because the smoothing override affects all draws.
#[test]
fn captions_across_system_faces_and_smoothing_modes() {
    font_init();
    for mode in [0, 1] {
        font_set_subpixel(mode);
        for face in 0..=4 {
            for size in [11, 12, 13, 14, 15, 16, 18, 20, 24, 28] {
                let center = font_caption_center(face, size);
                for h in [size as u32 + 7, size as u32 + 8, 41] {
                    let top = (h as i32 - center).div_euclid(2);
                    let mut pixels = vec![0xff000000; 64 * h as usize];
                    font_draw_string_buf(
                        pixels.as_mut_ptr(), 64, h, 0, top, u32::MAX, face, size, b"H".as_ptr(), 1,
                    );
                    let ink = |row: &[u32]| row.iter().any(|p| p & 255 >= 128);
                    let mut rows = pixels.chunks_exact(64);
                    let first = rows.clone().position(ink);
                    let last = rows.rposition(ink);
                    let label = format!("mode={mode} face={face} size={size} h={h}");
                    let first = first.expect(&label) as i32;
                    let last = last.expect(&label) as i32;
                    assert!((first + last + 1 - h as i32).abs() <= 1, "{label}: {first}..{last}");
                }
            }
        }
    }
}
