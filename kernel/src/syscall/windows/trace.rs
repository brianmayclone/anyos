//! Repetitive WXE diagnostics. Counts are one-based, scoped to a service
//! (or polling operation) and to the PE process for resolved stub indices.
use core::sync::atomic::{AtomicU32, Ordering};

pub(super) const SLOTS: usize = 256;

// Keep each socket operation independent, including accept and accept_into.
// Separate memory and process status queries by their request sizes.
pub(super) fn poll_index(nr: u32, op: u64, size: u64) -> Option<usize> {
    match (nr, op) {
        (0x0306, 1 | 17 | 18 | 25) => Some(op as usize),
        (0x030d, 2 | 9) => Some(26 + op as usize),
        (0x02b0, _) => Some(match size { 40 => 36, 72 => 37, 80 => 38, _ => return None }),
        _ => None,
    }
}

pub(super) fn sample(counter: &AtomicU32, interval: u32) -> Option<u32> {
    let count = counter.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    (count <= 4 || count % interval == 0).then_some(count)
}

pub(super) fn poll(index: usize) -> Option<u32> {
    static COUNTS: [AtomicU32; 39] = [const { AtomicU32::new(0) }; 39];
    sample(&COUNTS[index], 4096)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_polling_cannot_hide_other_events() {
        let mut seen = [false; 39];
        for (nr, arg, size) in [
            (0x306, 1, 0), (0x306, 17, 0), (0x306, 18, 0), (0x306, 25, 0),
            (0x30d, 2, 0), (0x30d, 9, 0), (0x2b0, 0, 40), (0x2b0, 1, 72),
            (0x2b0, 2, 80),
        ] {
            let i = poll_index(nr, arg, size).unwrap();
            assert!(!seen[i]);
            seen[i] = true;
        }
        assert_eq!(poll_index(0x306, 4, 0), None); // connect
        assert_eq!(poll_index(0x306, 23, 0), None); // open
        assert_eq!(poll_index(0x2b0, 0, 0), None);
    }

    #[test]
    fn first_calls_and_totals_survive_sampling() {
        let a = AtomicU32::new(0);
        let b = AtomicU32::new(0);
        let emitted: Vec<_> = (0..10000).filter_map(|_| sample(&a, 4096)).collect();
        assert_eq!(emitted, [1, 2, 3, 4, 4096, 8192]);
        assert_eq!(sample(&b, 4096), Some(1));
    }
}
