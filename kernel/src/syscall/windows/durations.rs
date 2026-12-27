//! How long the services of WXE take, for the verbose log. Counts alone do
//! not tell what makes a program slow. The time runs from entry to return and
//! contains waiting, page faults and other threads on the same processor.
use crate::arch::hal::cycles;
use alloc::{string::String, vec::Vec};
use core::fmt::Write;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

const SERVICES: usize = 0x340;
const REPORT_MS: u32 = 10_000;
const LINES: usize = 20;

static CYCLES: [AtomicU64; SERVICES] = [const { AtomicU64::new(0) }; SERVICES];
static CALLS: [AtomicU32; SERVICES] = [const { AtomicU32::new(0) }; SERVICES];
static REPORTED: AtomicU32 = AtomicU32::new(0);

/// Services with the largest sums first, as (service, cycles, calls).
fn largest(rows: impl Iterator<Item = (usize, u64, u32)>) -> Vec<(usize, u64, u32)> {
    let mut rows: Vec<_> = rows.filter(|row| row.2 != 0).collect();
    rows.sort_unstable_by_key(|row| core::cmp::Reverse(row.1));
    rows.truncate(LINES);
    rows
}

/// Run a service and add its time. Every ten seconds one line names the
/// services that took most since the start of the system.
pub(super) fn measured(nr: u32, serve: impl FnOnce() -> u64) -> u64 {
    let begun = cycles::now();
    let result = serve();
    let index = nr as usize;
    if index >= SERVICES {
        return result;
    }
    // Processors may differ by a few cycles.
    CYCLES[index].fetch_add(cycles::now().saturating_sub(begun), Relaxed);
    CALLS[index].fetch_add(1, Relaxed);
    let now = crate::syscall::handlers::sys_uptime_ms();
    let last = REPORTED.load(Relaxed);
    if crate::drivers::serial::is_verbose() && now.wrapping_sub(last) >= REPORT_MS && REPORTED.compare_exchange(last, now, Relaxed, Relaxed).is_ok() {
        let per_ms = (cycles::per_second() / 1000).max(1);
        let mut line = String::new();
        for (service, cycles, calls) in largest((0..SERVICES).map(|i| (i, CYCLES[i].load(Relaxed), CALLS[i].load(Relaxed)))) {
            let _ = write!(line, " {service:#06x}={}ms/{calls}", cycles / per_ms);
        }
        crate::serial_println!("wxe time:{}", line);
        super::samples::report();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unused_services_are_left_out_and_the_slowest_come_first() {
        let rows = largest([(1, 5, 1), (2, 90, 3), (3, 0, 0), (4, 50, 9)].into_iter());
        assert_eq!(rows, [(2, 90, 3), (4, 50, 9), (1, 5, 1)]);
        assert_eq!(largest((0..100).map(|i| (i, i as u64, 1))).len(), LINES);
    }
}
