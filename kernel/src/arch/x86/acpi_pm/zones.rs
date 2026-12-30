//! Snapshot of the ACPI thermal zones. Only the thread that owns the
//! interpreter reads them; everyone else gets the last values.

use crate::arch::x86::pit::real_ms_since_boot;
use crate::sync::spinlock::Spinlock;

const ZONES: usize = 8;
const PAUSE_MS: u64 = 15_000;
/// For firmware that takes long, as it may stop all processors meanwhile
const LONG_PAUSE_MS: u64 = 60_000;

extern "C" {
    fn anyos_thermal_init() -> u32;
    fn anyos_thermal_read(out: *mut [u32; ZONES]) -> u32;
}

#[derive(Clone, Copy)]
struct Snapshot {
    at: u64,
    pause: u64,
    /// Tenths of a kelvin, 0 without an answer
    values: [u32; ZONES],
}

static LAST: Spinlock<Option<Snapshot>> = Spinlock::new(None);

/// Are there zones? Once, after the batteries.
pub(super) fn init() -> bool {
    let count = unsafe { anyos_thermal_init() };
    crate::serial_verbose_println!("  ACPI PM: {} thermal zone(s)", count);
    count != 0
}

/// Read the zones if the last reading is old enough.
pub(super) fn sample() {
    let start = real_ms_since_boot();
    if LAST.lock().is_some_and(|last| start.wrapping_sub(last.at) < last.pause) {
        return;
    }
    let mut values = [0; ZONES];
    unsafe { anyos_thermal_read(&mut values) };
    let at = real_ms_since_boot();
    let pause = if at.wrapping_sub(start) >= 50 { LONG_PAUSE_MS } else { PAUSE_MS };
    *LAST.lock() = Some(Snapshot { at, pause, values });
}

/// Number and tenths of a degree Celsius of the zones that answered lately
pub(crate) fn temperatures() -> impl Iterator<Item = (u8, i32)> {
    // A worker may publish a newer timestamp while we acquire the lock.
    let snapshot = *LAST.lock();
    let now = real_ms_since_boot();
    let last = snapshot.filter(|last| now.wrapping_sub(last.at) <= 2 * last.pause);
    let values = last.map_or([0; ZONES], |last| last.values);
    (0u8..).zip(values).filter(|(_, value)| *value != 0).map(|(i, value)| (i, value as i32 - 2732))
}
