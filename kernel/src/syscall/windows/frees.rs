//! Who gives memory back, for the verbose log: calls of NtFreeVirtualMemory
//! per process, calling module, kind and size, with their time.
use super::{current_process_pd, read_user_u64, samples, WXE_PROCESSES};
use crate::arch::hal::cycles;
use crate::memory::{address::PhysAddr, vma::reservation};
use crate::sync::spinlock::Spinlock;
use alloc::{string::String, vec::Vec};
use core::fmt::Write;

const RELEASE: u32 = 0x8000;
/// Places on the stack to look for the caller.
const DEPTH: u64 = 96;
/// They pass the call on.
const PASSING: [&str; 5] = ["ntdll.dll", "kernel32.dll", "kernelbase.dll", "wxegdi.dll", "wxe64.dll"];
const SIZES: [(u64, &str); 5] = [(0x1000, "4K"), (0x1_0000, "64K"), (0x10_0000, "1M"), (0x1000_0000, "256M"), (u64::MAX, "more")];

struct Row {
    pd: u64,
    caller: String,
    release: bool,
    size: usize,
    calls: u32,
    cycles: u64,
    longest: u64,
}

static ROWS: Spinlock<Vec<Row>> = Spinlock::new(Vec::new());

/// The first address on the stack that belongs to a module which does not
/// pass the call on. A stale address may lie before it, so this is a hint.
fn caller(pd: u64, stack: u64) -> String {
    let words: Vec<u64> = (0..DEPTH).map_while(|i| read_user_u64(stack + i * 8)).collect();
    let table = WXE_PROCESSES.lock();
    let Some(process) = table.iter().find(|p| p.pd == pd) else { return String::new() };
    let module = |at: u64| process.modules.iter().find(|m| at >= m.base && at < m.base + u64::from(m.size));
    words.into_iter().filter_map(module).find(|m| !PASSING.iter().any(|p| m.name.eq_ignore_ascii_case(p)))
        .map_or_else(|| String::from("?"), |m| m.name.clone())
}

/// Bytes of a reservation from its base on.
fn extent(pd: u64, base: u64) -> u64 {
    let mut end = base;
    while let Some(piece) = reservation::query(PhysAddr::new(pd), end) {
        if piece.0 != base || piece.1 <= end {
            break;
        }
        end = piece.1;
    }
    end - base
}

fn class(bytes: u64) -> usize {
    SIZES.iter().position(|s| bytes <= s.0).unwrap_or(SIZES.len() - 1)
}

/// Run the service and add it to its row.
pub(super) fn measured(stack: u64, base: u64, size: u64, kind: u64, free: impl FnOnce() -> u32) -> u32 {
    let Some(pd) = current_process_pd().filter(|_| samples::active()) else { return free() };
    let release = kind as u32 == RELEASE;
    let base = read_user_u64(base).unwrap_or(0);
    let bytes = if release { extent(pd, base) } else { read_user_u64(size).unwrap_or(0) };
    let caller = caller(pd, stack);
    let begun = cycles::now();
    let status = free();
    let cycles = cycles::now().saturating_sub(begun);
    let size = class(bytes);
    let mut rows = ROWS.lock();
    match rows.iter_mut().find(|r| r.pd == pd && r.release == release && r.size == size && r.caller == caller) {
        Some(row) => {
            row.calls += 1;
            row.cycles += cycles;
            row.longest = row.longest.max(cycles);
        }
        None => rows.push(Row { pd, caller, release, size, calls: 1, cycles, longest: cycles }),
    }
    status
}

pub(super) fn report(pd: u64) {
    let per_us = (cycles::per_second() / 1_000_000).max(1);
    let mut lines: Vec<_> = {
        let rows = ROWS.lock();
        rows.iter().filter(|r| r.pd == pd).map(|r| {
            let mut line = String::new();
            let _ = write!(line, "wxe frees: {pd:#x} {} {} up to {} calls={} us={} longest={}", r.caller,
                if r.release { "release" } else { "decommit" }, SIZES[r.size].1, r.calls, r.cycles / per_us, r.longest / per_us);
            (r.cycles, line)
        }).collect()
    };
    lines.sort_unstable_by_key(|l| core::cmp::Reverse(l.0));
    for (_, line) in lines.into_iter().take(20) {
        crate::serial_println!("{}", line);
    }
}

pub(super) fn ended(pd: u64) {
    ROWS.lock().retain(|r| r.pd != pd);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_have_classes() {
        let names: Vec<_> = [1, 0x1000, 0x1001, 0x1_0000, 0x10_0000, 0x10_0001, 1 << 40].iter().map(|b| SIZES[class(*b)].1).collect();
        assert_eq!(names, ["4K", "4K", "64K", "64K", "1M", "256M", "more"]);
    }
}
