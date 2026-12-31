//! What somebody needs who looks at a network that stopped: when something was
//! last received and sent, who delivers and what the chips wait for. Only
//! counters and times, no addresses, so that a picture of it can be shared.
//! `ifconfig --health` shows it.
use crate::arch::hal::{timer_current_ticks, timer_frequency_hz};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Counters of a driver, as far as its chip has them
#[derive(Clone, Copy, Default)]
pub struct ChipHealth {
    pub interrupts: u32,
    /// Received frames that nobody has fetched
    pub unread: u32,
    /// Frames that wait to be sent
    pub unsent: u32,
    /// State, allowed events and command, in the words of the chip
    pub registers: [u32; 3],
}

/// Time of an event in ticks, zero before the first one
pub(super) struct Moment(AtomicU32);
impl Moment {
    const fn new() -> Self {
        Self(AtomicU32::new(0))
    }
    pub fn now(&self) {
        self.0.store(timer_current_ticks().max(1), Relaxed);
    }
    fn age_ms(&self) -> u32 {
        match self.0.load(Relaxed) {
            0 => NEVER,
            at => ms(timer_current_ticks().wrapping_sub(at)),
        }
    }
}
fn ms(ticks: u32) -> u32 {
    (u64::from(ticks) * 1000 / timer_frequency_hz().max(1)).min(u64::from(NEVER - 1)) as u32
}
const NEVER: u32 = u32::MAX;

pub(super) static RECEIVED: Moment = Moment::new();
pub(super) static SENT: Moment = Moment::new();
pub(super) static NOT_SENT: AtomicU32 = AtomicU32::new(0);
/// Deliveries taken back from ended threads
pub(super) static TAKEN_BACK: AtomicU32 = AtomicU32::new(0);
static LEASED: Moment = Moment::new();
static LEASE_FAILURES: AtomicU32 = AtomicU32::new(0);

pub(crate) fn leased(ok: bool) {
    if ok {
        LEASED.now();
    } else {
        LEASE_FAILURES.fetch_add(1, Relaxed);
    }
}

const WORDS: usize = 16;
const ADAPTERS: usize = 8;
pub const BYTES: usize = (WORDS + ADAPTERS * 8) * 4;

/// 16 general numbers, then 8 for each adapter whose driver reports any.
pub(crate) fn report() -> [u8; BYTES] {
    let mut words = [0u32; WORDS + ADAPTERS * 8];
    let stats = super::io_stats();
    let (delivering, waiting) = super::primary_rx::state();
    let gateway = super::config().gateway;
    let neighbors = super::arp::entries_with_age();
    let answer = neighbors.iter().find(|n| n.0 == gateway).map_or(NEVER, |n| ms(n.2));
    words[..13].copy_from_slice(&[
        2, // version of this layout
        stats.rx_packets as u32,
        RECEIVED.age_ms(),
        stats.tx_packets as u32,
        SENT.age_ms(),
        NOT_SENT.load(Relaxed),
        delivering.into(),
        waiting as u32,
        TAKEN_BACK.load(Relaxed),
        neighbors.len() as u32,
        answer,
        LEASED.age_ms(),
        LEASE_FAILURES.load(Relaxed),
    ]);
    // The generation tells which adapter it is, and is a new one after a switch.
    let rows = crate::drivers::network::adapters().into_iter().filter_map(|a| {
        let generation = if a.preferred {
            let (cfg, _, generation) = super::physical_config_identity();
            // Switched since the adapters were counted
            if cfg.mac.0 != a.mac {
                return None;
            }
            generation
        } else {
            super::links::state(a.mac)?.1
        };
        Some((a.health?, generation as u32))
    });
    for (row, (h, generation)) in words[WORDS..].chunks_exact_mut(8).zip(rows) {
        row[..4].copy_from_slice(&[1, h.interrupts, h.unread, h.unsent]);
        row[4..7].copy_from_slice(&h.registers);
        row[7] = generation;
    }
    let mut out = [0; BYTES];
    for (to, word) in out.chunks_exact_mut(4).zip(words) {
        to.copy_from_slice(&word.to_le_bytes());
    }
    out
}
