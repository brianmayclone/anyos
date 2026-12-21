//! Schedule one short Ethernet batch at a time between normal USB ticks.
//! Every iteration sleeps. Long controller operations do not accumulate
//! catch-up work and the hotplug interval is independent of packet rate.
pub(super) struct Schedule {
    class_tick: u32,
    port_tick: u32,
    busy: u8,
}

impl Schedule {
    pub fn new(now: u32) -> Self {
        Self {
            class_tick: now.wrapping_sub(10),
            port_tick: now,
            busy: 0,
        }
    }
    pub fn due(&mut self, now: u32) -> (bool, bool) {
        let classes = now.wrapping_sub(self.class_tick) >= 10;
        let ports = now.wrapping_sub(self.port_tick) >= 500;
        if classes {
            self.class_tick = now;
        }
        if ports {
            self.port_tick = now;
        }
        (classes, ports)
    }
    pub fn sleep_ms(&mut self, now: u32, activity: bool) -> u32 {
        // A short RX burst normally produces TX replies on another thread.
        self.busy = if activity {
            12
        } else {
            self.busy.saturating_sub(1)
        };
        if self.busy != 0 {
            return 1;
        }
        10u32
            .saturating_sub(now.wrapping_sub(self.class_tick))
            .max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loaded_and_idle_have_same_hid_and_hotplug_cadence() {
        for activity in [false, true] {
            let start = u32::MAX - 245;
            let mut s = Schedule::new(start);
            let mut time = 0;
            let mut calls = 0;
            while time <= 1000 {
                let now = start.wrapping_add(time);
                let (hid, hotplug) = s.due(now);
                assert_eq!(hid, time % 10 == 0);
                assert_eq!(hotplug, time != 0 && time % 500 == 0);
                let wait = s.sleep_ms(now, activity);
                assert!(wait >= 1);
                time += wait;
                calls += 1;
            }
            assert_eq!(calls, if activity { 1001 } else { 101 });
        }
    }
    #[test]
    fn burst_expires_and_stalls_never_spin() {
        let mut s = Schedule::new(0);
        s.due(0);
        assert_eq!(s.sleep_ms(0, true), 1);
        for i in 1..=12 {
            s.due(i);
            s.sleep_ms(i, false);
        }
        assert_eq!(s.sleep_ms(12, false), 8);
        assert_eq!(s.sleep_ms(80, false), 1);
        assert_eq!(s.due(81), (true, false));
        assert_eq!(s.sleep_ms(81, false), 10);
    }
}
