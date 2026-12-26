//! Repetitive WXE diagnostics. Counts are one-based, scoped to a service
//! (or polling operation) and to the PE process for unresolved stub indices.
use core::sync::atomic::{AtomicU32, Ordering};

pub(super) const SLOTS: usize = 256;
const POLL_COUNTERS: usize = 45;

// Keep each socket operation independent, including accept and accept_into.
// Separate memory and process status queries by their request sizes.
pub(super) fn poll_index(nr: u32, op: u64, size: u64) -> Option<usize> {
    match (nr, op) {
        (0x0306, 1 | 17 | 18 | 25) => Some(op as usize),
        (0x030d, 2 | 9) => Some(26 + op as usize),
        // COM class, result, ROT, invocation and progress polls.
        (0x0312, 3) => Some(39),
        (0x0312, 6) => Some(40),
        (0x0312, 12) => Some(41),
        (0x0312, 14) => Some(42),
        (0x0312, 16) => Some(43),
        (0x0312, 17) => Some(44),
        (0x02b0, _) => Some(match size { 40 => 36, 72 => 37, 80 => 38, _ => return None }),
        _ => None,
    }
}

pub(super) fn sample(counter: &AtomicU32, interval: u32) -> Option<u32> {
    sample_after(counter, 4, interval)
}

/// Report the first `complete` calls and then one call per interval.
pub(super) fn sample_after(counter: &AtomicU32, complete: u32, interval: u32) -> Option<u32> {
    let count = counter.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    (count <= complete || count % interval == 0).then_some(count)
}

pub(super) fn poll(index: usize) -> Option<u32> {
    static COUNTS: [AtomicU32; POLL_COUNTERS] = [const { AtomicU32::new(0) }; POLL_COUNTERS];
    sample(&COUNTS[index], 4096)
}

/// Whether an answer is new. Programs repeat their probes, so each
/// combination of operation, name and error is reported once.
fn first_answer(seen: &[AtomicU32], operation: &str, name: &str, error: u32) -> bool {
    let hash = operation.bytes().chain(name.bytes()).chain(error.to_le_bytes())
        .fold(0x811c_9dc5u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)) | 1;
    seen[(hash >> 8) as usize % seen.len()].swap(hash, Ordering::Relaxed) != hash
}

/// Tell how a request for a file, its attributes or a search ended. Error 0
/// is success.
pub(super) fn answered(operation: &str, name: &str, error: u32) {
    static SEEN: [AtomicU32; 16384] = [const { AtomicU32::new(0) }; 16384];
    if crate::drivers::serial::is_verbose() && first_answer(&SEEN, operation, name, error) {
        crate::serial_println!("wxe file: {} '{}' error {}", operation, name, error);
    }
}

/// Tell that a service left a new last error. Each process reports a
/// combination of service and error once.
pub(super) fn refused(nr: u32, a1: u64, a2: u64, error: u32) {
    static SEEN: [AtomicU32; 16384] = [const { AtomicU32::new(0) }; 16384];
    let pid = super::handles::current_identity().map_or(0, |(pid, _)| pid);
    let place = [pid.to_le_bytes(), nr.to_le_bytes()].concat();
    let hash = place.iter().chain(&error.to_le_bytes())
        .fold(0x811c_9dc5u32, |hash, byte| (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)) | 1;
    if SEEN[(hash >> 8) as usize % SEEN.len()].swap(hash, Ordering::Relaxed) != hash {
        crate::serial_println!("wxe refused: P{} service {:#06x} error {} a1={:#x} a2={:#x}", pid, nr, error, a1, a2);
    }
}

/// The counter of a library service, by its offset from the first one.
/// Offsets beyond the table have none and stay complete.
pub(super) fn library_counter(offset: u32) -> Option<&'static AtomicU32> {
    static COUNTS: [AtomicU32; 256] = [const { AtomicU32::new(0) }; 256];
    COUNTS.get(offset as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_answer_is_reported_once() {
        let seen = [const { AtomicU32::new(0) }; 4096];
        assert!(first_answer(&seen, "open", "C:/a", 2));
        assert!(!first_answer(&seen, "open", "C:/a", 2));
        assert!(first_answer(&seen, "open", "C:/a", 5));
        assert!(first_answer(&seen, "search", "C:/a", 2));
    }

    #[test]
    fn socket_polling_cannot_hide_other_events() {
        let mut seen = [false; POLL_COUNTERS];
        for (nr, arg, size) in [
            (0x306, 1, 0), (0x306, 17, 0), (0x306, 18, 0), (0x306, 25, 0),
            (0x30d, 2, 0), (0x30d, 9, 0), (0x2b0, 0, 40), (0x2b0, 1, 72),
            (0x2b0, 2, 80),
            (0x312, 3, 0), (0x312, 6, 0), (0x312, 12, 0),
            (0x312, 14, 0), (0x312, 16, 0), (0x312, 17, 0),
        ] {
            let i = poll_index(nr, arg, size).unwrap();
            assert!(!seen[i]);
            seen[i] = true;
        }
        assert_eq!(poll_index(0x306, 4, 0), None); // connect
        assert_eq!(poll_index(0x306, 23, 0), None); // open
        assert_eq!(poll_index(0x2b0, 0, 0), None);
        for op in [1, 2, 4, 5, 7, 8, 9, 10, 11, 13, 15] {
            assert_eq!(poll_index(0x312, op, 0), None);
        }
    }

    #[test]
    fn first_calls_and_totals_survive_sampling() {
        let a = AtomicU32::new(0);
        let b = AtomicU32::new(0);
        let emitted = (0..10000).filter_map(|_| sample(&a, 4096));
        assert!(emitted.eq([1, 2, 3, 4, 4096, 8192]));
        assert_eq!(sample(&b, 4096), Some(1));
    }

    #[test]
    fn frequent_services_are_sampled_after_their_first_calls() {
        let counter = AtomicU32::new(0);
        let seen = (0..10_000).filter(|_| sample_after(&counter, 256, 4096).is_some()).count();
        assert_eq!(seen, 256 + 2);
    }

    #[test]
    fn library_services_have_their_own_counters() {
        let a = library_counter(0x1a).unwrap();
        let b = library_counter(0x2c).unwrap();
        assert!(!core::ptr::eq(a, b));
        assert!(library_counter(256).is_none());
    }
}
