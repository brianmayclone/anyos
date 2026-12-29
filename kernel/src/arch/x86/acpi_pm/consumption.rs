// SPDX-License-Identifier: MIT
//! What the computer takes out of its batteries, for the log: the rate that
//! the firmware reports, and an average from the charge that is gone, because
//! some firmwares report no rate or a wrong one.

/// Shorter times give no exact average: the charge changes in steps.
const AVERAGE_AFTER_MS: u32 = 5 * 60_000;
/// The computer slept in between, or the firmware did not answer.
const GAP_MS: u32 = 90_000;
/// Time between two lines
const LINE_MS: u32 = 60_000;
const UNKNOWN: u32 = u32::MAX;

pub struct Meter {
    /// Time and charge when the use of the batteries began, time of the last sample
    since: Option<(u32, u32, u32)>,
    line: Option<u32>,
    slots: u8,
    unit: u32,
}

impl Meter {
    pub const fn new() -> Self {
        Self { since: None, line: None, slots: 0, unit: UNKNOWN }
    }
    /// Each battery is status, state, remaining, full and unit. The answer
    /// tells that a line is due, with the average use per hour if it is known.
    pub fn sample(&mut self, now: u32, packs: &[[u32; 5]], online: u32) -> Option<Option<u32>> {
        let mut slots = 0u8;
        let mut unit = UNKNOWN;
        let mut discharging = false;
        // The firmware reader supplies at most eight slots. A pack that
        // disappears takes its remaining charge with it.
        for (i, pack) in packs.iter().enumerate().filter(|(_, p)| here(p)) {
            slots |= 1u8.checked_shl(i as u32)?;
            unit = pack[4];
            discharging |= pack[1] != UNKNOWN && pack[1] & 1 != 0;
        }
        if slots != self.slots || unit != self.unit {
            self.since = None;
            self.slots = slots;
            self.unit = unit;
        }
        if slots == 0 {
            return None;
        }
        let used = online == 0 || online == UNKNOWN && discharging;
        let average = if used { self.average(now, packs) } else { None };
        if !used {
            self.since = None;
        }
        let due = match self.line {
            None => true,
            Some(last) => used && now.wrapping_sub(last) >= LINE_MS,
        };
        due.then(|| {
            self.line = Some(now);
            average
        })
    }
    fn average(&mut self, now: u32, packs: &[[u32; 5]]) -> Option<u32> {
        let Some(left) = charge(packs) else {
            self.since = None;
            return None;
        };
        let (start, before) = match self.since {
            Some((start, before, last)) if now.wrapping_sub(last) < GAP_MS && left <= before => (start, before),
            _ => (now, left),
        };
        self.since = Some((start, before, now));
        let passed = now.wrapping_sub(start);
        let rate = u64::from(before - left) * 3_600_000 / u64::from(passed.max(1));
        (passed >= AVERAGE_AFTER_MS).then_some(rate.min(u32::MAX.into()) as u32)
    }
}

pub fn here(pack: &[u32; 5]) -> bool {
    pack[0] != UNKNOWN && pack[0] & 17 == 17
}

/// Sum of the batteries that are there. Nothing if one gives no number.
fn charge(packs: &[[u32; 5]]) -> Option<u32> {
    let mut sum: Option<(u32, u32)> = None;
    for &[_, _, left, _, unit] in packs.iter().filter(|p| here(p)) {
        let (all, first) = sum.unwrap_or((0, unit));
        if left == UNKNOWN || unit > 1 || unit != first {
            return None;
        }
        sum = Some((all.checked_add(left)?, unit));
    }
    sum.map(|(all, _)| all)
}

/// A number, or a question mark for what the firmware does not know
pub struct Known(pub u32);
impl core::fmt::Display for Known {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.0 == UNKNOWN { f.write_str("?") } else { write!(f, "{}", self.0) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MINUTE: u32 = 60_000;

    fn pack(left: u32) -> [u32; 5] {
        [0x1f, 1, left, 50_000, 0]
    }

    #[test]
    fn thirty_watts_are_thirty_watts() {
        // 500 mWh in a minute, a sample every 5 seconds. The clock may wrap around.
        for from in [0, u32::MAX - 2 * MINUTE] {
            let mut meter = Meter::new();
            let lines: Vec<_> = (0..=120u32)
                .filter_map(|i| {
                    let now = from.wrapping_add(i * 5000);
                    meter.sample(now, &[pack(40_000 - i * 500 / 12)], 0).map(|average| (i / 12, average))
                })
                .collect();
            assert_eq!(lines.iter().map(|l| l.0).collect::<Vec<_>>(), (0..=10).collect::<Vec<_>>());
            assert!(lines[..5].iter().all(|l| l.1.is_none()));
            assert!(lines[5..].iter().all(|l| l.1 == Some(30_000)));
        }
    }
    #[test]
    fn mains_power_gives_one_line_and_starts_over() {
        let mut meter = Meter::new();
        assert_eq!(meter.sample(0, &[pack(40_000)], 1), Some(None));
        assert_eq!(meter.sample(5 * MINUTE, &[pack(40_000)], 1), None);
        for m in 6..=10 {
            assert_eq!(meter.sample(m * MINUTE, &[pack(40_000 - m)], 0), Some(None));
        }
        // Two hours asleep are no time of use.
        assert_eq!(meter.sample(130 * MINUTE, &[pack(30_000)], 0), Some(None));
        assert_eq!(meter.sample(131 * MINUTE, &[pack(29_900)], 0), Some(None));
    }
    #[test]
    fn without_an_adapter_the_battery_tells() {
        let mut meter = Meter::new();
        meter.sample(0, &[pack(9)], UNKNOWN);
        assert_eq!(meter.sample(MINUTE, &[pack(9)], UNKNOWN), Some(None));
        assert_eq!(meter.sample(2 * MINUTE, &[[0x1f, 2, 9, 9, 0]], UNKNOWN), None);
        assert_eq!(meter.sample(3 * MINUTE, &[[0x1f, UNKNOWN, 9, 9, 0]], UNKNOWN), None);
    }
    #[test]
    fn batteries_add_up_and_unknown_values_give_nothing() {
        assert_eq!(charge(&[pack(1), [0xf, 0, 9, 9, 0], pack(2)]), Some(3));
        assert_eq!(charge(&[pack(1), [0x1f, 1, 5, 9, 1]]), None);
        assert_eq!(charge(&[pack(UNKNOWN)]), None);
        assert_eq!(charge(&[[UNKNOWN; 5]]), None);
        assert_eq!(Meter::new().sample(0, &[[UNKNOWN; 5]], 0), None);
        assert_eq!(Meter::new().sample(0, &[], 0), None);
        assert_eq!(format!("{} {}", Known(5), Known(UNKNOWN)), "5 ?");
    }

    #[test]
    fn removal_starts_a_new_five_minute_interval() {
        let mut meter = Meter::new();
        let absent = [0xf, UNKNOWN, UNKNOWN, UNKNOWN, UNKNOWN];
        for minute in 0..=7 {
            let other = if minute < 2 { pack(30_000) } else { absent };
            let value = meter.sample(minute * MINUTE, &[pack(40_000), other], 0);
            assert_eq!(value, Some((minute == 7).then_some(0)));
        }
    }

    #[test]
    fn different_slots_units_and_empty_samples_break_continuity() {
        let absent = [0xf, UNKNOWN, UNKNOWN, UNKNOWN, UNKNOWN];
        for replacement in [[absent, pack(20_000)], [[0x1f, 1, 20000, 50000, 1], absent],
                            [absent, absent]] {
            let mut meter = Meter::new();
            for minute in 0..5 {
                meter.sample(minute * MINUTE, &[pack(40_000), absent], 0);
            }
            assert!(meter.sample(5 * MINUTE - 20_000, &replacement, 0).flatten().is_none());
            assert_eq!(meter.sample(5 * MINUTE, &[pack(10_000), absent], 0), Some(None));
        }
    }

    #[test]
    fn only_the_remaining_pack_contributes_after_removal() {
        let absent = [0xf, UNKNOWN, UNKNOWN, UNKNOWN, UNKNOWN];
        for kept in [0, 7] {
            let mut meter = Meter::new();
            let mut packs = [absent; 8];
            packs[7 - kept] = pack(30_000);
            packs[kept] = pack(40_000);
            assert_eq!(meter.sample(0, &packs, 0), Some(None));
            packs[7 - kept] = absent;
            for minute in 0..=6 {
                packs[kept] = pack(40_000 - 500 * minute);
                let result = meter.sample((minute + 1) * MINUTE, &packs, 0);
                assert_eq!(result, Some((minute >= 5).then_some(30_000)));
            }
        }
    }
}
