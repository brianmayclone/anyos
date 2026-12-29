// SPDX-License-Identifier: MIT
//! The window and monitor bounds are physical. A canvas point is logical.
type Point = (i32, i32);

pub fn desktop(origin: Point, canvas: Point, point: Point, scale: u32) -> Point {
    // Round the combined offset once, like the control's painted edge.
    let x = libpixel::dpi::edge(canvas.0 + point.0, scale);
    let y = libpixel::dpi::edge(canvas.1 + point.1, scale);
    (origin.0 + x, origin.1 + y)
}

pub fn inside(point: Point, left: i32, top: i32, right: i32, bottom: i32) -> bool {
    (left..right).contains(&point.0) && (top..bottom).contains(&point.1)
}

#[test]
fn same_click_at_three_scales() {
    for (scale, origin, canvas, local) in [
        (100, (112, 94), (12, 96), (334, 230)),
        (150, (17, 103), (12, 96), (282, 115)),
        (200, (24, 138), (12, 112), (205, 29)),
    ] {
        assert_eq!(desktop(origin, canvas, local, scale), (458, 420));
    }
}

#[test]
fn monitor_edges_are_exclusive_on_the_right_and_bottom() {
    let edge = desktop((1000, -30), (11, 11), (5, 9), 150);
    assert_eq!(edge, (1024, 0));
    assert!(!inside(edge, 0, 0, 1024, 768));
    assert!(inside(edge, 1024, 0, 2048, 768));
    assert!(inside((1023, 767), 0, 0, 1024, 768));
    assert!(!inside((1023, 768), 0, 0, 1024, 768));
    assert!(inside((-1, 0), -1024, 0, 0, 768));
}
