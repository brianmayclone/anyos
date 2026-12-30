//! Two dates of the real calendar on which the still lake looks different.

use core::sync::atomic::{AtomicU32, Ordering};

use crate::state::GameState;

/// Month, day and hour as one number, for pictures of another day.
static CHOSEN: AtomicU32 = AtomicU32::new(0);

#[cfg(feature = "scenes")]
pub fn choose(date: u32) {
    CHOSEN.store(date, Ordering::Relaxed);
}

/// Month, day and hour as one number, like 40812.
fn today() -> u32 {
    match CHOSEN.load(Ordering::Relaxed) {
        0 => {
            let now = anyos_std::timezone::now();
            now.month * 10_000 + now.day * 100 + now.hour
        }
        date => date,
    }
}

pub fn blooms(date: u32) -> bool {
    date / 100 == 408
}

pub fn falls(date: u32) -> bool {
    (8_08_18..8_09_06).contains(&date)
}

/// Look at the calendar now and then.
pub fn step(s: &mut GameState, now: u32) {
    if now.wrapping_sub(s.turned) > 350 {
        s.turned = now;
        s.sim.world.turn_the_field(crate::mesh::sunflower::step(crate::clock::hour(now)));
    }
    if now.wrapping_sub(s.almanac) < 5_000 && s.almanac != 0 {
        return;
    }
    s.almanac = now.max(1);
    let date = today();
    s.renderer.falls = falls(date);
    s.sim.world.bloom_at_the_lake(blooms(date));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_and_a_night() {
        assert!(blooms(4_08_00) && blooms(4_08_23) && !blooms(4_09_00) && !blooms(4_07_23));
        assert!(falls(8_08_18) && falls(8_08_23) && falls(8_09_05) && !falls(8_09_06) && !falls(8_08_12));
    }
}
