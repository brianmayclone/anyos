//! Straight-alpha pixels for transparent dock layers. Premultiplying here
//! would apply alpha a second time when the desktop composites the window.
#[inline]
pub fn alpha_blend(src: u32, dst: u32) -> u32 {
    let a = src >> 24;
    if a == 0 { return dst; }
    if a == 255 || dst >> 24 == 0 { return src; }
    let b = ((dst >> 24) * (255 - a) + 127) / 255;
    let total = a + b;
    let channel = |shift: u32| {
        let v = ((src >> shift) & 255) * a + ((dst >> shift) & 255) * b;
        ((v + total / 2) / total) << shift
    };
    (total << 24) | channel(16) | channel(8) | channel(0)
}

#[path = "../../../../libs/librender/src/coverage.rs"]
mod arc;
pub use arc::samples as coverage;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coverage_is_symmetric_and_monotonic() {
        for r in 1..=64 {
            for y in 0..r {
                let mut last = 0;
                for x in 0..r {
                    let c = coverage(x, y, r);
                    assert_eq!(c, coverage(y, x, r));
                    assert!(c >= last && c <= 64);
                    last = c;
                }
            }
        }
        assert!((1..64).contains(&coverage(0, 0, 1)));
    }
    #[test]
    fn translucent_edges_preserve_colour() {
        assert_eq!(alpha_blend(0x20FFFFFF, 0), 0x20FFFFFF);
        assert_eq!(alpha_blend(0x80FFFFFF, 0x80FFFFFF), 0xC0FFFFFF);
        assert_eq!(alpha_blend(0x80FFFFFF, 0xFF000000), 0xFF808080);
    }
}

/// Distance of a pixel centre to a rounded box in 1/16 pixels.
pub fn distance(x: i32, y: i32, w: i32, h: i32, r: i32) -> i32 {
    let r = r.min(w / 2).min(h / 2) * 16;
    let axis = |v: i32, len: i32| (r - v * 16 - 8).max(v * 16 + 8 - (len * 16 - r));
    let (dx, dy) = (axis(x, w), axis(y, h));
    if dx > 0 && dy > 0 {
        let n = (dx * dx + dy * dy) as u32;
        let (mut a, mut b) = (n, n / 2 + 1);
        while b < a {
            a = b;
            b = (a + n / a) / 2;
        }
        a as i32 - r
    } else {
        dx.max(dy) - r
    }
}

/// Share (0..=16) of a pixel that lies inside a shape at this distance.
pub fn inside(distance: i32) -> u32 {
    (8 - distance).clamp(0, 16) as u32
}

pub fn weaken(color: u32, share: u32) -> u32 {
    (color & 0xffffff) | (((color >> 24) * share + 8) / 16) << 24
}

/// Falloff of a soft shadow: no visible edge at the end of its reach.
pub fn shade(distance: i32, reach: i32, peak: u32) -> u32 {
    let reach = (reach * 16).max(1) as u64;
    let rest = reach - (distance.max(0) as u64).min(reach);
    ((peak as u64 * rest * rest) / (reach * reach)) as u32
}

#[cfg(test)]
mod panel_tests {
    use super::*;
    #[test]
    fn panel_distance_and_shadow_are_symmetric_and_fade_out() {
        for (w, h, r) in [(60, 40, 12), (61, 41, 20), (9, 9, 4)] {
            for y in -10..h + 10 {
                for x in -10..w + 10 {
                    let d = distance(x, y, w, h, r);
                    assert_eq!(d, distance(w - 1 - x, y, w, h, r));
                    assert_eq!(d, distance(x, h - 1 - y, w, h, r));
                }
            }
            assert_eq!(inside(distance(w / 2, 0, w, h, r)), 16);
            assert_eq!(inside(distance(w / 2, -1, w, h, r)), 0);
        }
        let mut last = shade(0, 18, 80);
        assert_eq!(last, 80);
        for d in 1..=18 * 16 {
            let next = shade(d, 18, 80);
            assert!(next <= last && last - next <= 1);
            last = next;
        }
        assert_eq!(last, 0);
    }
}
