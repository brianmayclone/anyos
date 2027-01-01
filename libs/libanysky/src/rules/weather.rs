//! Day, wind and storms follow from the time and the seed alone, so they are
//! the same whether somebody watches or not.

use crate::math::hash2;

pub const DAY: u64 = 480_000;
const SLOT: u64 = 1_200_000;

/// Light in thousandths. The first half of the day is bright.
pub fn sun(now: u64) -> i32 {
    let p = now % DAY;
    if p >= DAY / 2 { 0 } else { (p.min(DAY / 2 - p) * 1000 / 30_000).min(1000) as i32 }
}

/// Kilowatts of one wind wheel, 10 to 60.
pub fn wind(seed: u32, now: u64) -> i32 {
    const STEP: u64 = 60_000;
    let at = |n: u64| 10 + (hash2(n as i32, 7, seed) % 51) as i32;
    let (n, p) = (now / STEP, (now % STEP) as i32);
    at(n) + (at(n + 1) - at(n)) * p / STEP as i32
}

/// The storm of this part of the calendar: begin, end and strength 1 to 3.
/// The first twenty minutes are calm.
pub fn storm_in(seed: u32, slot: u64) -> Option<(u64, u64, u8)> {
    if slot == 0 {
        return None;
    }
    let h = |k| u64::from(hash2(slot as i32, k, seed ^ 0x5707));
    let begin = slot * SLOT + h(1) % 900_000;
    Some((begin, begin + 60_000 + h(2) % 90_000, [1, 1, 2, 2, 3][(h(3) % 5) as usize]))
}

pub fn storm(seed: u32, now: u64) -> u8 {
    storm_in(seed, now / SLOT).filter(|s| (s.0..s.1).contains(&now)).map_or(0, |s| s.2)
}

/// The next storm that has not ended yet.
pub fn next_storm(seed: u32, now: u64) -> (u64, u64, u8) {
    (now / SLOT..).find_map(|n| storm_in(seed, n).filter(|s| s.1 > now)).unwrap_or((now, now, 0))
}
