// SPDX-License-Identifier: MIT
//! In a trace: whether page tables that the driver writes through the processor hold
//! afterwards what they shall. A driver that says yes and writes nothing leaves a card
//! that fails at the first work, and says nothing about why.
use super::{
    abi_full::Place,
    memory::abi::{mode, operation, Entry, MapWindow, Paging, SetRoot},
};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

const WORDS: usize = 512;
/// Room for three times all tables of the system
const LINES: u32 = 160;

/// The first page of a table that was to get a valid entry, looked at again later
static LAST: AtomicU64 = AtomicU64::new(0);

/// Where the driver writes its next commands
static START: AtomicU64 = AtomicU64::new(0);
/// Enough for the first program of a driver
const STEPS: u32 = 40;

/// Where the processor sees the first table, which is at the start of the card's memory
static WINDOW: AtomicU64 = AtomicU64::new(0);
/// Tables of the first programs are in this part of the window.
const NEAR: u64 = 1 << 20;

/// Entries of a root that say more than "nothing here". The driver adds some of its own.
unsafe fn root(function: &Place, set: &SetRoot) {
    static TOLD: AtomicU32 = AtomicU32::new(0);
    let (window, offset) = (WINDOW.load(Ordering::Relaxed), set.table.offset());
    if window == 0 || offset >= NEAR || TOLD.fetch_add(1, Ordering::Relaxed) >= 6 {
        return;
    }
    let all = (0..set.entries.min(2048) as usize).map(|i| (i, ((window + offset) as *const u64).add(i).read_volatile()));
    let used: Vec<_> = all.filter(|(_, e)| e >> 12 != 0).take(24).collect();
    crate::serial_println!("NT display: {:?} for root {:#x}, entries {:x?}", function, offset, used);
}

/// A page of a table before a call
pub(super) struct Before {
    table: u64,
    words: Vec<u64>,
}

/// Only for addresses of the window that the engine keeps open for its tables.
unsafe fn read(table: u64) -> Vec<u64> {
    (0..WORDS).map(|i| (table as *const u64).add(i).read_volatile()).collect()
}
fn filled(words: &[u64]) -> usize {
    words.iter().filter(|w| **w != 0).count()
}

/// Whether writes of the processor stay there at all. The first call empties this table,
/// and the card does not know it yet.
unsafe fn try_window(table: u64) {
    const PATTERN: u64 = 0x5a5a_1234_a5a5_4320;
    let word = (table as *mut u64).add(WORDS - 1);
    let old = word.read_volatile();
    word.write_volatile(PATTERN);
    core::sync::atomic::fence(Ordering::SeqCst);
    let seen = word.read_volatile();
    word.write_volatile(old);
    crate::serial_println!("NT display: window had {:#x}, took {:#x}: {}", old, seen, seen == PATTERN);
}

pub(super) unsafe fn before(function: &Place, argument: u64) -> Option<Before> {
    static TOLD: AtomicU32 = AtomicU32::new(0);
    match function {
        Place::MapCpuHostAperture => {
            let wish = &*(argument as *const MapWindow);
            let last = (wish.count as usize).checked_sub(1)?;
            let (window, memory) = (wish.window as *const u32, wish.memory as *const u64);
            crate::serial_println!(
                "NT display: window pages {:#x} to {:#x} show pages {:#x} to {:#x} of segment {}",
                *window, *window.add(last), *memory, *memory.add(last), wish.segment
            );
            None
        }
        Place::BuildPagingBuffer => {
            let paging = &*(argument as *const Paging);
            if paging.buffer != 0 {
                START.store(paging.buffer, Ordering::Relaxed);
                return None;
            }
            if paging.operation != operation::UPDATE_TABLE {
                return None;
            }
            let update = &paging.work.update;
            if update.mode != mode::PROCESSOR || TOLD.fetch_add(1, Ordering::Relaxed) >= LINES {
                return None;
            }
            let table = (&raw const update.table).cast::<u64>().read_unaligned();
            let entry = (update.entries as *const Entry).read();
            crate::serial_println!(
                "NT display: table {:#x} level {} from {:#x} count {:#x} flags {:#x} process {:#x} for {:#x}: {:x?}",
                table, update.level, update.first, update.count, update.flags, update.process, update.first_address, entry
            );
            if entry.flags & 1 != 0 {
                LAST.store(table, Ordering::Relaxed);
            }
            static TRIED: AtomicU32 = AtomicU32::new(0);
            if TRIED.fetch_add(1, Ordering::Relaxed) == 0 {
                WINDOW.store(table, Ordering::Relaxed);
                try_window(table);
            }
            Some(Before { table, words: read(table) })
        }
        _ => None,
    }
}

/// What the driver wants the card to do for one step: the step, then its commands.
/// Of long ones the start and the end.
unsafe fn commands(paging: &Paging) {
    static TOLD: AtomicU32 = AtomicU32::new(0);
    let start = START.swap(0, Ordering::Relaxed);
    if start == 0 || TOLD.fetch_add(1, Ordering::Relaxed) >= STEPS {
        return;
    }
    let step = paging.work.reserved;
    let count = (paging.buffer.saturating_sub(start) / 4).min(1 << 15) as usize;
    let read = |from: usize, to: usize| -> Vec<u32> {
        (from..to).map(|i| (start as *const u32).add(i).read_volatile()).collect()
    };
    crate::serial_println!(
        "NT display: step {} at {:#x} with {:x?} wrote {:#x} bytes: {:x?}",
        paging.operation, paging.written, &step[..28], count * 4, read(0, count.min(64))
    );
    if count > 64 {
        crate::serial_println!("NT display: step {} ends with {:x?}", paging.operation, read(count.saturating_sub(16).max(64), count));
    }
}

pub(super) unsafe fn after(function: &Place, argument: u64, before: Option<Before>) {
    if matches!(function, Place::BuildPagingBuffer) {
        commands(&*(argument as *const Paging));
    }
    if matches!(function, Place::SetRootPageTable) {
        root(function, &*(argument as *const SetRoot));
    }
    static AGAIN: AtomicU32 = AtomicU32::new(0);
    if let Some(Before { table, words }) = before {
        let now = read(table);
        let changed = (0..WORDS).find(|i| words[*i] != now[*i]);
        crate::serial_println!(
            "NT display: table {:#x} had {} words, has {}, first change {:x?}",
            table, filled(&words), filled(&now), changed.map(|i| (i, now[i]))
        );
    }
    let table = LAST.load(Ordering::Relaxed);
    // Only for the first engine: a later one has another window.
    if matches!(function, Place::CreateContext | Place::SetRootPageTable) && table != 0 && AGAIN.fetch_add(1, Ordering::Relaxed) < 2 {
        crate::serial_println!("NT display: after {:?} table {:#x} has {} words", function, table, filled(&read(table)));
    }
}

/// What a driver gets and says about new memory, with its own data for the first one
pub(super) unsafe fn memory(function: &Place, argument: u64, when: &str) {
    static TOLD: AtomicU32 = AtomicU32::new(0);
    let words = |at: u64, count: usize| -> Vec<u64> {
        (0..count).map(|i| (at as *const u64).add(i).read_unaligned()).collect()
    };
    // Where the pointer to the data and its length are, in the list or in the call itself
    let (all, private) = match function {
        Place::GetStandardAllocationDriverData => (words(argument, 7), [2, 3]),
        Place::CreateAllocation => (words(words(argument, 3)[2], 11), [0, 1]),
        Place::OpenAllocation => (words(words(argument, 2)[1], 4), [1, 2]),
        _ => return,
    };
    if TOLD.fetch_add(1, Ordering::Relaxed) >= 24 {
        return;
    }
    crate::serial_println!("NT display: {} {:?}: {:x?}", when, function, all);
    let (at, bytes) = (all[private[0]], (all[private[1]] as u32 as usize).min(4096));
    if at != 0 {
        crate::serial_println!("NT display: {} {:?} its data: {:x?}", when, function, words(at, bytes / 8));
    }
}
