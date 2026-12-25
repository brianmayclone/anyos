//! Pixels of content turned by any angle.
use super::floor_f32;

/// The four premultiplied pixels around a point, mixed by distance. The point
/// is given in pixels of a `w` by `h` picture; outside it is transparent.
pub(super) fn sample(x: f32, y: f32, w: i32, h: i32, at: impl Fn(i32, i32) -> u32) -> u32 {
    let (x, y) = (x - 0.5, y - 0.5);
    let (left, top) = (floor_f32(x), floor_f32(y));
    if left < -1 || top < -1 || left >= w || top >= h {
        return 0;
    }
    let right = ((x - left as f32) * 16.0 + 0.5) as u32;
    let below = ((y - top as f32) * 16.0 + 0.5) as u32;
    let mut sums = [0u32; 2];
    for (dx, dy, weight) in [
        (0, 0, (16 - right) * (16 - below)), (1, 0, right * (16 - below)),
        (0, 1, (16 - right) * below), (1, 1, right * below),
    ] {
        let (px, py) = (left + dx, top + dy);
        if weight == 0 || px < 0 || py < 0 || px >= w || py >= h {
            continue;
        }
        let pixel = at(px, py);
        // Two channels at a time, each with room for the factor 256.
        sums[0] += (pixel & 0x00ff_00ff) * weight;
        sums[1] += (pixel >> 8 & 0x00ff_00ff) * weight;
    }
    let [low, high] = sums.map(|sum| (sum + 0x0080_0080) >> 8 & 0x00ff_00ff);
    low | high << 8
}

#[test]
fn points_between_pixels_are_mixed() {
    let at = |x, _| [0xff00_00ff, 0xffff_0000][x as usize];
    assert_eq!(sample(0.5, 0.5, 2, 1, at), 0xff00_00ff);
    assert_eq!(sample(1.5, 0.5, 2, 1, at), 0xffff_0000);
    let half = sample(1.0, 0.5, 2, 1, at);
    assert!((half >> 24) >= 0xfe && (half >> 16 & 255).abs_diff(127) < 2 && (half & 255).abs_diff(127) < 2, "{half:x}");
    assert_eq!(sample(2.0, 0.5, 2, 1, at) >> 24, 0x80);
    assert_eq!(sample(3.0, 0.5, 2, 1, at), 0);
}
