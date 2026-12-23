//! Host tests for the compositor menu bar's shared paint and hit bounds.
extern crate alloc;
#[path = "../system/compositor/compositor/src/menu/layout.rs"]
mod layout;

#[test]
fn keep_short_titles_and_reserve_the_status_area() {
    let natural = [290, 40, 42, 170, 45];
    assert_eq!(layout::title_limit(&natural, 650), 290);
    assert_eq!(layout::title_limit(&natural, 327), 100);
    assert_eq!(layout::title_limit(&[], 300), 0);
    for budget in 0..650 {
        let cap = layout::title_limit(&natural, budget);
        let occupied = |limit| natural.iter().map(|&w| w.min(limit)).sum::<u32>();
        assert!(occupied(cap) <= budget);
        assert!(cap == 290 || occupied(cap + 1) > budget);
    }
}

#[path = "../libs/librender/src/coverage.rs"]
pub mod coverage;
#[path = "../system/compositor/shared/src/panel.rs"]
mod panel;

#[test]
fn rounded_panel_has_symmetric_coverage_and_no_dark_fringe() {
    for r in [1, 5, 10, 13, 20, 30] {
        let w = 2 * r + 9;
        let h = 2 * r + 4;
        let mut pixels = vec![0xdeadbeef; (w * h) as usize];
        panel::paint(&mut pixels, w, h, r, 0xf0ffffff, 0xffffffff);
        let at = |x, y| pixels[(y * w + x) as usize];
        for y in 0..h / 2 {
            for x in 0..w / 2 {
                let p = at(x, y);
                assert_eq!(p, at(w - 1 - x, y));
                assert_eq!(p, at(x, h - 1 - y));
                let n = coverage::samples(x as i32, y as i32, r as i32);
                if n == 0 {
                    assert_eq!(p, 0);
                } else {
                    assert_eq!(p & 0xffffff, 0xffffff);
                    assert!(((240 * n + 32) / 64..=(255 * n + 32) / 64).contains(&(p >> 24)));
                }
            }
        }
        assert_eq!(at(r, 0), 0xffffffff);
        assert_eq!(at(r, 1), 0xf0ffffff);
    }
}

#[test]
fn status_icon_padding_does_not_change_visual_scale() {
    assert_eq!(layout::artwork(&[0; 256], 16), (0, 0, 0, 0));
    assert_eq!(layout::fit_artwork(0, 0, 16), (0, 0));
    for (side, scale) in [(16, 1), (48, 3)] {
        for size in [16, 20, 24, 32, 48] {
            for (x, y, w, h) in [(0, 0, 16, 8), (3, 7, 12, 6), (0, 0, 6, 12), (4, 5, 8, 8)] {
                let (x, y, w, h) = (x * scale, y * scale, w * scale, h * scale);
                let mut pixels = vec![0; (side * side) as usize];
                for row in y..y + h {
                    pixels[(row * side + x) as usize..(row * side + x + w) as usize].fill(0xff000000);
                }
                assert_eq!(layout::artwork(&pixels, side), (x, y, w, h));
                let (dw, dh) = layout::fit_artwork(w, h, size);
                assert_eq!(dw.max(dh), size);
                assert_eq!(dw * h, dh * w);
            }
        }
    }
}

#[test]
fn smaller_status_icons_keep_the_weight_of_their_lines() {
    // Columns of red and nothing: every size keeps half of the ink, and the
    // transparent half does not darken the colour.
    let pixels: Vec<u32> = (0..48 * 48).map(|i| if i % 2 == 0 { 0xffff0000 } else { 0 }).collect();
    for size in [16, 20, 24, 28, 32, 40, 48] {
        let out = layout::shrink(&pixels, 48, (0, 0, 48, 48), (size, size));
        assert_eq!(out.len(), (size * size) as usize);
        assert!(out.iter().all(|p| p >> 24 == 0 || p & 0xffffff == 0xff0000));
        let ink: u64 = out.iter().map(|p| (p >> 24) as u64).sum();
        let mean = ink / (size * size) as u64;
        assert!((126..=129).contains(&mean), "{size}: {mean}");
    }
    let one = layout::shrink(&pixels, 48, (0, 0, 48, 48), (48, 48));
    assert_eq!(one, pixels);
}

#[test]
fn submenus_follow_their_item() {
    // File, Recent > (a, b > (c)), Quit
    let flags = [0, 8, 0x100, 0x108, 0x200, 0];
    assert_eq!(layout::rows(&flags, None), [0, 1, 5]);
    assert_eq!(layout::rows(&flags, Some(1)), [2, 3]);
    assert_eq!(layout::rows(&flags, Some(3)), [4]);
    assert!(layout::rows(&flags, Some(5)).is_empty());
    assert!(layout::rows(&[], None).is_empty());
}

#[test]
fn submenus_stay_on_the_screen() {
    let screen = (1024, 768);
    assert_eq!(layout::beside((100, 200), 60, (180, 300), screen, 28, 4), (296, 60));
    assert_eq!(layout::beside((800, 200), 60, (180, 300), screen, 28, 4), (624, 60));
    assert_eq!(layout::beside((100, 200), 700, (180, 300), screen, 28, 4), (296, 468));
    assert_eq!(layout::beside((100, 200), 700, (180, 800), screen, 28, 4), (296, 28));
}

#[test]
fn keyboard_brings_rows_into_view() {
    assert_eq!(layout::reveal(0, 10, 40, 200, 1000), 0);
    assert_eq!(layout::reveal(0, 300, 330, 200, 1000), 130);
    assert_eq!(layout::reveal(400, 300, 330, 200, 1000), 300);
    assert_eq!(layout::reveal(0, 990, 1020, 200, 1000), 800);
    assert_eq!(layout::reveal(0, -10, 20, 300, 200), 0);
}
