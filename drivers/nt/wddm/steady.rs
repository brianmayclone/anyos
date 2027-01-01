// SPDX-License-Identifier: MIT
//! Work without a pause after the self test, only with the feature
//! `display-endurance-test`. Each round makes a new program and a new screen, lets the
//! card draw, reads every point back and gives all of it up again. The first error
//! stops the driver, so that nothing hides what came before it.
use super::{engine::Engine, ground::Kernel, proof};
use crate::{arch::x86::pit, memory::physical};

const MS: u64 = 10_000;
/// So often a line goes to the log
const TOLD_MS: u64 = 10_000;
/// From then on the system has started its own programs and memory may not shrink by
/// more than this. One lost page a round is more than that in half an hour.
const SETTLED_MS: u64 = 60_000;
const MOST_LOST: i64 = 128 << 20;

pub(super) struct Steady {
    start: u64,
    told: u64,
    rounds: u32,
    slowest: u64,
    /// Once everything that stays is there
    free: Option<usize>,
}

impl Steady {
    pub(super) fn new() -> Self {
        let now = pit::elapsed_100ns() / MS;
        Self { start: now, told: now, rounds: 0, slowest: 0, free: None }
    }
    /// The card is gone although nobody stopped its driver.
    pub(super) fn lost(&self) {
        crate::serial_println!("NT display: endurance FAILED after {} rounds, the card is lost", self.rounds);
    }
    /// One round. False if the card made a mistake or memory is lost.
    pub(super) fn round(&mut self, engine: &mut Engine<Kernel>) -> bool {
        let before = pit::elapsed_100ns() / MS;
        let result = proof::draw(engine, proof::SIZES[0], false);
        let now = pit::elapsed_100ns() / MS;
        self.rounds += 1;
        self.slowest = self.slowest.max(now - before);
        if !matches!(result, Ok(true)) {
            crate::serial_println!(
                "NT display: endurance FAILED in round {} after {} s, {:?}", self.rounds, (now - self.start) / 1000, result
            );
            return false;
        }
        if now - self.told >= TOLD_MS {
            let free = physical::free_frames();
            if self.free.is_none() && now - self.start >= SETTLED_MS {
                self.free = Some(free);
            }
            let change = self.free.map_or(0, |first| (free as i64 - first as i64) * 4096);
            crate::serial_println!(
                "NT display: endurance {} s, {} rounds, 0 points wrong, slowest {} ms, free memory {} KiB",
                (now - self.start) / 1000, self.rounds, self.slowest, change / 1024
            );
            if change < -MOST_LOST {
                crate::serial_println!("NT display: endurance FAILED, {} KiB of memory are lost", -change / 1024);
                return false;
            }
            (self.told, self.slowest) = (now, 0);
        }
        true
    }
}
