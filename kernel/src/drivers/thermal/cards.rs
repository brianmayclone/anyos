// SPDX-License-Identifier: MIT
//! Temperatures that graphics drivers report. They decide when to ask their
//! card, so that nobody wakes a sleeping one. An old value is worth nothing: a
//! driver that stopped or a card that went to sleep has no temperature.
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

const FREE: u32 = u32::MAX;
const VALID_MS: u64 = 20_000;
/// Below and above, the sensor or the driver is wrong. In 0.1 °C.
const PLAUSIBLE: core::ops::RangeInclusive<i32> = -400..=1500;

struct Card {
    /// Domain, bus, slot and function. A place is never given back.
    pci: AtomicU32,
    /// Uptime in ms above the lowest 16 bits, temperature in them. 0 for none.
    value: AtomicU64,
}

pub(crate) struct Cards([Card; 8]);

static CARDS: Cards = Cards::new();

impl Cards {
    pub(crate) const fn new() -> Self {
        Self([const { Card { pci: AtomicU32::new(FREE), value: AtomicU64::new(0) } }; 8])
    }
    /// False if the value is dropped. Takes no lock.
    pub(crate) fn report(&self, pci: u32, temp: i32, now: u64) -> bool {
        if pci == FREE || !PLAUSIBLE.contains(&temp) {
            return false;
        }
        let place = self.0.iter().find(|card| {
            match card.pci.compare_exchange(FREE, pci, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => true,
                Err(owner) => owner == pci,
            }
        });
        if let Some(card) = place {
            card.value.store(now.max(1) << 16 | temp as u16 as u64, Ordering::Release);
        }
        place.is_some()
    }
    /// Number and temperature of every card with a current value
    pub(crate) fn current(&self, now: u64) -> impl Iterator<Item = (u8, i32)> + '_ {
        self.0.iter().enumerate().filter_map(move |(number, card)| {
            let value = card.value.load(Ordering::Acquire);
            (value != 0 && now.saturating_sub(value >> 16) <= VALID_MS)
                .then_some((number as u8, value as u16 as i16 as i32))
        })
    }
}

pub(crate) fn report(pci: u32, temp: i32) {
    CARDS.report(pci, temp, crate::arch::x86::pit::real_ms_since_boot());
}
pub(super) fn temperatures() -> impl Iterator<Item = (u8, i32)> {
    CARDS.current(crate::arch::x86::pit::real_ms_since_boot())
}

#[cfg(feature = "kunit")]
pub(crate) fn test_cards(ctx: &mut crate::kunit::TestContext) {
    let cards = Cards::new();
    let now = |at: u64| cards.current(at).collect::<alloc::vec::Vec<_>>();
    ctx.expect_eq(now(5), alloc::vec![], "nothing reported");
    ctx.expect_true(cards.report(0x100, 520, 0) && cards.report(0x300, -15, 1000), "two cards");
    ctx.expect_eq(now(1000), alloc::vec![(0, 520), (1, -15)], "both");
    ctx.expect_true(!cards.report(0x100, 1501, 2000) && !cards.report(0x100, -2732, 2000), "not plausible");
    ctx.expect_eq(now(20_001), alloc::vec![(0, 520), (1, -15)], "still current");
    ctx.expect_eq(now(20_002), alloc::vec![(1, -15)], "the first one is old");
    ctx.expect_true(cards.report(0x100, 610, 90_000), "reports again");
    ctx.expect_eq(now(90_000), alloc::vec![(0, 610)], "with the same number");
    for card in 2..8 {
        ctx.expect_true(cards.report(card, 400, 90_000), "a place");
    }
    ctx.expect_true(!cards.report(9, 400, 90_000), "no place left");
    ctx.expect_true(cards.report(0x300, 410, 90_000), "but for a known one");
}
