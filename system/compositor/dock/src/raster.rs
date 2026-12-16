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

/// Smoothstep at the ends of the straight highlight, in physical pixels.
/// The first and last samples must vanish even when a short dock is zoomed.
pub fn highlight_at(offset: u32, length: u32, fade: u32, colour: u32) -> u32 {
    let edge = offset.min(length.saturating_sub(1 + offset));
    let ramp = fade.min(length / 3).max(1);
    if edge >= ramp {
        return colour;
    }
    let t = edge * 1000 / ramp;
    let weight = t * t * (3000 - 2 * t) / 1_000_000;
    let alpha = ((colour >> 24) * weight + 500) / 1000;
    (colour & 0xFFFFFF) | alpha << 24
}

#[cfg(test)]
#[test]
fn highlight_has_no_hard_ends_and_is_symmetric() {
    for length in [1, 2, 17, 100, 377, 658, 1040] {
        assert_eq!(highlight_at(0, length, 72, 0x55FFFFFF) >> 24, 0);
        let mut last = 0;
        for i in 0..=(length - 1) / 2 {
            let colour = highlight_at(i, length, 72, 0x55FFFFFF);
            assert_eq!(colour, highlight_at(length - 1 - i, length, 72, 0x55FFFFFF));
            assert!(colour >= last);
            last = colour;
        }
    }
}
