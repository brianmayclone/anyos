//! Per-tab JS clock. Each VM advances only when its timer job runs. Time
//! spent servicing another tab still counts toward this tab's deadline.

#[derive(Default)]
pub(crate) struct TimerClock {
    last_ms: Option<u32>,
    quiet_ticks: u16,
}

impl TimerClock {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn complete(&mut self, changed: bool, fired: usize) {
        self.quiet_ticks = if changed || fired == 0 {
            0
        } else {
            self.quiet_ticks.saturating_add(1)
        };
    }

    /// Negative means overdue. Retaining that information in the comparison
    /// prevents an earlier tab with a busy timer from starving its neighbours.
    pub fn remaining(&mut self, now: u32, requested_ms: u64, idle: bool) -> i64 {
        let age = now.wrapping_sub(*self.last_ms.get_or_insert(now));
        let floor = match (idle, self.quiet_ticks) {
            // requestAnimationFrame already requests a 16 ms period.
            // A plain timeout should not have to wait for the next frame.
            (false, _) => 4,
            (true, 0) => 16,
            (true, 24..) => 5000,
            (true, 8..) => 1000,
            _ => 250,
        };
        let delay = requested_ms.clamp(floor, i32::MAX as u64);
        delay as i64 - i64::from(age)
    }

    pub fn advance(&mut self, now: u32) -> u32 {
        now.wrapping_sub(self.last_ms.replace(now).unwrap_or(now))
            .max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_timer_cannot_starve_other_tab() {
        let mut a = TimerClock::default();
        let mut b = TimerClock::default();
        assert_eq!(a.remaining(100, 1, false), 4);
        assert_eq!(b.remaining(100, 40, false), 40);
        assert_eq!(a.advance(116), 16);
        assert_eq!(a.advance(132), 16);
        // The 4ms timer was due at 136, before the other tab at 140.
        // Once serviced, its next callback must yield to the overdue tab.
        assert!(a.remaining(149, 1, false) < b.remaining(149, 40, false));
        assert_eq!(a.advance(149), 17);
        assert!(b.remaining(149, 40, false) < a.remaining(149, 1, false));
        assert_eq!(b.advance(149), 49);
    }

    #[test]
    fn visible_animation_bypasses_idle_backoff() {
        let mut clock = TimerClock::default();
        for _ in 0..30 {
            clock.complete(false, 1);
        }
        assert_eq!(clock.remaining(20, 1, true), 5000);
        assert_eq!(clock.remaining(21, 16, false), 15);
        assert_eq!(clock.remaining(21, 0, false), 3);
        assert_eq!(clock.remaining(24, 0, false), 0);
        assert_eq!(clock.remaining(24, 500, false), 496);
        clock.reset();
        assert_eq!(clock.remaining(100, 1, true), 16);
    }

    #[test]
    fn matches_real_elapsed_across_clock_wrap() {
        let mut clock = TimerClock::default();
        assert_eq!(clock.remaining(u32::MAX - 7, 16, false), 16);
        assert_eq!(clock.remaining(8, 16, false), 0);
        assert_eq!(clock.advance(18), 26);
    }
}
