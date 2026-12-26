//! The time that a guest reads without leaving its processor. AVM measures the
//! time stamp counter once and tells the guest its speed, in the way of KVM,
//! which Linux, the BSD systems and SeaBIOS know. A guest that has to measure
//! it by itself fails, because each access to a timer takes too long, and then
//! asks a slow clock chip for the time, thousands of times per second.
use core::sync::atomic::{AtomicU64, Ordering};

/// Time of day when the clock started, and the clock itself.
pub(super) const WALL: u32 = 0x4b56_4d00;
pub(super) const SYSTEM: u32 = 0x4b56_4d01;
const ENABLED: u64 = 1;
/// All processors read the same time.
const STABLE: u8 = 1;
const NANOSECONDS: u64 = 1_000_000_000;
/// Shorter measurements are not exact enough.
const MEASURE_MS: u32 = 200;

/// CPUID leaves: the interface of KVM with nothing but its clock.
pub(super) const LEAVES: [(u32, [u32; 4]); 2] = [
    (0x4000_0000, [
        0x4000_0001,
        u32::from_le_bytes(*b"KVMK"),
        u32::from_le_bytes(*b"VMKV"),
        u32::from_le_bytes(*b"M\0\0\0"),
    ]),
    (0x4000_0001, [1 << 3 | 1 << 24, 0, 0, 0]),
];

/// Start of the measurement: counter and milliseconds. There is one machine
/// in a process.
static COUNTER: AtomicU64 = AtomicU64::new(0);
static MILLISECONDS: AtomicU64 = AtomicU64::new(0);
static HZ: AtomicU64 = AtomicU64::new(0);

pub(super) fn counter() -> u64 {
    // SAFETY: every processor that can run AVM has the counter.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// The counter at the moment at which a millisecond begins.
fn edge() -> (u64, u32) {
    let mut tries = 0;
    let mut last = (counter(), anyos_std::sys::uptime_ms());
    loop {
        let now = (counter(), anyos_std::sys::uptime_ms());
        // Somebody else may have used the processor in between.
        let quick = now.0.wrapping_sub(last.0) < 200_000 || tries > 20;
        if now.1 != last.1 {
            if quick {
                return now;
            }
            tries += 1;
        }
        last = now;
    }
}

pub(super) fn start() {
    let (counter, ms) = edge();
    COUNTER.store(counter, Ordering::Relaxed);
    MILLISECONDS.store(ms.into(), Ordering::Relaxed);
}

/// Ticks of the counter in a second.
pub(super) fn hz() -> u64 {
    let known = HZ.load(Ordering::Relaxed);
    if known != 0 {
        return known;
    }
    let first = MILLISECONDS.load(Ordering::Relaxed) as u32;
    let passed = anyos_std::sys::uptime_ms().wrapping_sub(first);
    if passed < MEASURE_MS {
        anyos_std::process::sleep(MEASURE_MS - passed);
    }
    let (counter, ms) = edge();
    let hz = speed(counter.wrapping_sub(COUNTER.load(Ordering::Relaxed)), ms.wrapping_sub(first));
    HZ.store(hz, Ordering::Relaxed);
    hz
}

fn speed(ticks: u64, ms: u32) -> u64 {
    ((ticks as u128 * 1000 / ms.max(1) as u128) as u64).max(1)
}

/// Ticks since the start of the machine.
pub(super) fn elapsed() -> u64 {
    counter().wrapping_sub(COUNTER.load(Ordering::Relaxed))
}

/// The registers of KVM's clock. The guest names a place in its memory, and
/// finds there how to turn the counter into nanoseconds.
pub(super) fn write(ram: &mut [u8], register: u32, value: u64, now: i64) {
    let start = COUNTER.load(Ordering::Relaxed);
    if register == WALL {
        publish(ram, value, &wall_page(now, elapsed(), hz()));
    } else if value & ENABLED != 0 {
        publish(ram, value & !ENABLED, &time_page(start, hz()));
    }
}

/// Seconds and nanoseconds at the start of the machine.
fn wall_page(now: i64, elapsed: u64, hz: u64) -> [u8; 12] {
    let passed = (elapsed as u128 * NANOSECONDS as u128 / hz as u128) as i128;
    let start = (now as i128 * NANOSECONDS as i128 - passed).max(0);
    let mut page = [0; 12];
    page[4..8].copy_from_slice(&((start / NANOSECONDS as i128) as u32).to_le_bytes());
    page[8..].copy_from_slice(&((start % NANOSECONDS as i128) as u32).to_le_bytes());
    page
}

/// Nanoseconds are the ticks, shifted, times a fraction of 32 bits.
fn time_page(start: u64, hz: u64) -> [u8; 32] {
    let scale = |digits: i32| ((NANOSECONDS as u128) << (32 + digits)) / hz as u128;
    let fits = |digits: i32| scale(digits) <= u32::MAX as u128;
    // As many digits as fit. Counters of real processors are far from the ends.
    let digits = (-31..=31).rev().find(|&digits| fits(digits)).unwrap_or(-31);
    let mut page = [0; 32];
    page[8..16].copy_from_slice(&start.to_le_bytes());
    page[24..28].copy_from_slice(&(scale(digits) as u32).to_le_bytes());
    page[28] = -digits as i8 as u8;
    page[29] = STABLE;
    page
}

/// An odd version in the first word tells readers to wait.
fn publish(ram: &mut [u8], address: u64, page: &[u8]) {
    let Ok(at) = usize::try_from(address) else { return };
    let Some(place) = at.checked_add(page.len()).and_then(|end| ram.get_mut(at..end)) else { return };
    if at % 4 != 0 {
        return;
    }
    let version = u32::from_le_bytes([place[0], place[1], place[2], place[3]]) & !1;
    let (head, body) = place.split_at_mut(4);
    head.copy_from_slice(&(version | 1).to_le_bytes());
    core::sync::atomic::fence(Ordering::SeqCst);
    body.copy_from_slice(&page[4..]);
    core::sync::atomic::fence(Ordering::SeqCst);
    head.copy_from_slice(&version.wrapping_add(2).to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As a guest reads it.
    fn nanoseconds(page: &[u8], counter: u64) -> u64 {
        let word = |at: usize| u64::from_le_bytes(page[at..at + 8].try_into().unwrap());
        let ticks = counter - word(8);
        let shift = page[28] as i8;
        let ticks = if shift < 0 { ticks >> -shift } else { ticks << shift };
        word(16) + ((ticks as u128 * (word(24) as u32) as u128) >> 32) as u64
    }

    #[test]
    fn the_guest_calculates_the_right_time() {
        for hz in [600_000_000, 999_999_937, 1_000_000_000, 2_599_998_123, 3_792_876_000, 5_700_000_000] {
            let page = time_page(77, hz);
            assert!(u32::from_le_bytes(page[24..28].try_into().unwrap()) >= 1 << 31);
            for seconds in [1, 60, 86_400] {
                let got = nanoseconds(&page, 77 + hz * seconds);
                let error = got.abs_diff(seconds * NANOSECONDS);
                assert!(error <= seconds + 16, "{hz} {seconds} {error}");
            }
        }
    }

    #[test]
    fn the_day_begins_before_the_time_that_has_passed() {
        let page = wall_page(1_800_000_000, 2_500_000_000, 1_000_000_000);
        assert_eq!(page[4..8], 1_799_999_997u32.to_le_bytes());
        assert_eq!(page[8..], 500_000_000u32.to_le_bytes());
        assert_eq!(wall_page(0, 5, 1)[4..], [0; 8]);
    }

    #[test]
    fn pages_go_only_into_the_memory_of_the_guest() {
        let mut ram = [0xff; 64];
        for address in [40, 64, 2, u64::MAX, u64::MAX - 31, 1 << 40] {
            publish(&mut ram, address, &[1; 32]);
            assert_eq!(ram, [0xff; 64]);
        }
        ram[32..36].copy_from_slice(&7u32.to_le_bytes());
        publish(&mut ram, 32, &[1; 32]);
        assert_eq!((ram[32], ram[36], ram[63], ram[31]), (8, 1, 1, 0xff));
    }

    #[test]
    fn a_measurement_becomes_a_speed() {
        assert_eq!(speed(759_600_000, 200), 3_798_000_000);
        assert_eq!((speed(5, 0), speed(0, 3)), (5000, 1));
    }
}
