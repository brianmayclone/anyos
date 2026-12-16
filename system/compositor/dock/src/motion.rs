//! Reversible, time-based animation in thousandths. No frame-rate assumptions.
pub fn ease(from: i32, to: i32, elapsed_ms: u32, duration_ms: u32) -> i32 {
    if elapsed_ms >= duration_ms {
        return to;
    }
    let rest = 1000 - (elapsed_ms * 1000 / duration_ms) as i32;
    to + (from - to) * (rest * rest / 1000) / 1000
}

/// A smooth bell with zero slope at the icon centre and the edge of its range.
pub fn magnify(distance: i32, radius: i32, extra: i32, progress: i32) -> u32 {
    if distance >= radius || extra <= 0 {
        return 0;
    }
    let d = distance * 1000 / radius;
    let weight = 1000 - d * d * (3000 - 2 * d) / 1_000_000;
    ((extra * weight * progress + 500_000) / 1_000_000) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slide_can_reverse_without_jumping() {
        let middle = ease(1000, 0, 70, 180);
        assert!(middle > 0 && middle < 1000);
        assert_eq!(ease(middle, 1000, 0, 180), middle);
        let mut last = middle;
        for ms in 1..=200 {
            let frame = ease(middle, 1000, ms, 180);
            assert!(frame >= last && frame <= 1000);
            last = frame;
        }
        assert_eq!(last, 1000);
    }
    #[test]
    fn magnification_is_bounded_and_continuous() {
        let mut last = 108;
        assert_eq!(magnify(0, 150, 108, 1000), last);
        for px in 1..=151 {
            let next = magnify(px, 150, 108, 1000);
            assert!(next <= last && last - next <= 2);
            last = next;
        }
        assert_eq!(last, 0);
        assert_eq!(magnify(0, 150, 108, 0), 0);
    }
}
