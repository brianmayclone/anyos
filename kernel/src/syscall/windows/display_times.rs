// SPDX-License-Identifier: MIT
//! In a kernel for tests of real cards: how long the calls of a graphics driver's library
//! take, and how much of that they only stand at the gate of the driver in the kernel. A
//! picture needs many of them, so this tells where its time goes.
use crate::{arch::x86::pit, drivers::nt::{display::CALLS, stood}};
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

const CALLS_MOST: usize = 256;
/// 100 ns between two lines
const PAUSE: u64 = 40_000_000;
/// The most expensive calls of a line
const SHOWN: usize = 10;

struct Times {
    count: AtomicU32,
    /// Microseconds together, those at the gate, and the longest call
    all: AtomicU64,
    gate: AtomicU64,
    longest: AtomicU64,
}
static TIMES: [Times; CALLS_MOST] = [const {
    Times { count: AtomicU32::new(0), all: AtomicU64::new(0), gate: AtomicU64::new(0), longest: AtomicU64::new(0) }
}; CALLS_MOST];
static NEXT: AtomicU64 = AtomicU64::new(0);

pub(super) struct Begun(u64, u64);

pub(super) fn begin() -> Begun {
    Begun(pit::elapsed_100ns(), stood())
}

pub(super) fn end(op: u32, begun: Begun) {
    let Some(times) = TIMES.get(op as usize) else { return };
    let now = pit::elapsed_100ns();
    let us = now.saturating_sub(begun.0) / 10;
    times.count.fetch_add(1, Relaxed);
    times.all.fetch_add(us, Relaxed);
    times.gate.fetch_add(stood().saturating_sub(begun.1), Relaxed);
    times.longest.fetch_max(us, Relaxed);
    let next = NEXT.load(Relaxed);
    if now >= next && NEXT.compare_exchange(next, now + PAUSE, Relaxed, Relaxed).is_ok() {
        tell();
    }
}

fn tell() {
    let mut all: Vec<(usize, u32, [u64; 3])> = TIMES.iter().enumerate()
        .map(|(op, t)| (op, t.count.swap(0, Relaxed), [&t.all, &t.gate, &t.longest].map(|v| v.swap(0, Relaxed))))
        .filter(|one| one.1 != 0)
        .collect();
    all.sort_unstable_by_key(|one| core::cmp::Reverse(one.2[0]));
    let mut text = String::new();
    for (op, count, [us, gate, longest]) in all.into_iter().take(SHOWN) {
        let name = CALLS.get(op).map_or("unknown", |c| c.name.trim_start_matches("D3DKMT"));
        text.push_str(&format!(" {}={}/{}us/gate{}/max{}", name, count, us, gate, longest));
    }
    crate::serial_println!("NT calls:{}", text);
}
