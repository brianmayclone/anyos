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

/// Two cascaded low-pass filters keep the zoom centre continuous when
/// pointer events arrive in bursts. Positions use eight fractional bits.
#[derive(Default)]
pub struct Focus {
    lead: i64,
    centre: i64,
    tick: u32,
}

impl Focus {
    pub fn position(&self) -> i32 {
        ((self.centre + 128) >> 8) as i32
    }

    pub fn follow(&mut self, target: i32, now: u32, hz: u32, snap: bool) -> bool {
        let target = i64::from(target) * 256;
        let dt = i64::from(now.wrapping_sub(self.tick)) * 1000 / i64::from(hz.max(1));
        self.tick = now;
        if snap {
            self.lead = target;
            self.centre = target;
        } else {
            // A long idle interval precedes the first movement, so it
            // must not make the very first frame jump to the destination.
            let dt = dt.clamp(1, 32);
            let step = |v: i64, goal: i64| {
                if (goal - v).abs() < 64 { goal } else { v + (goal - v) * dt / (dt + 10) }
            };
            self.lead = step(self.lead, target);
            self.centre = step(self.centre, self.lead);
        }
        self.centre != target || self.lead != target
    }
}

#[cfg(test)]
mod focus_tests {
    use super::*;
    #[test]
    fn focus_settles_without_overshoot_after_idle_and_reversal() {
        let mut f = Focus::default();
        f.follow(100, 0, 1000, true);
        assert!(f.follow(300, 500, 1000, false));
        assert!((101..300).contains(&f.position()));
        let mut moving = true;
        for i in 1..=12 {
            moving = f.follow(80, 500+i*16, 1000, false);
            assert!((80..300).contains(&f.position()));
        }
        assert!(!moving);
        assert_eq!(f.position(),80);
    }
}
