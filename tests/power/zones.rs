// SPDX-License-Identifier: MIT
//! Exercise the ACPI zone snapshot with a simulated clock and firmware.
//! rustc --edition 2021 --test tests/power/zones.rs
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

static NOW: AtomicU64 = AtomicU64::new(0);
static LATENCY: AtomicU64 = AtomicU64::new(0);
static VALUE: AtomicU32 = AtomicU32::new(0);
static PUBLISH: AtomicBool = AtomicBool::new(false);

#[macro_export]
macro_rules! serial_verbose_println {
    ($($arg:tt)*) => {};
}

#[path = "../../kernel/src/arch/x86/acpi_pm/zones.rs"]
mod zones;

mod arch {
    pub mod x86 {
        pub mod pit {
            pub fn real_ms_since_boot() -> u64 {
                crate::NOW.load(crate::Relaxed)
            }
        }
    }
}

mod sync {
    pub mod spinlock {
        use crate::{zones, Relaxed, PUBLISH};

        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self {
                Self(std::sync::Mutex::new(value))
            }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                // Model the worker finishing just before a reader gets the lock.
                if PUBLISH.swap(false, Relaxed) {
                    zones::sample();
                }
                self.0.try_lock().unwrap()
            }
        }
    }
}

#[no_mangle]
extern "C" fn anyos_thermal_init() -> u32 {
    2
}

#[no_mangle]
extern "C" fn anyos_thermal_read(values: &mut [u32; 8]) -> u32 {
    NOW.fetch_add(LATENCY.load(Relaxed), Relaxed);
    values[1] = VALUE.load(Relaxed);
    2
}

#[test]
fn zone_refresh_and_expiry() {
    assert!(zones::init());
    let readings = || zones::temperatures().collect::<Vec<_>>();
    assert!(readings().is_empty());
    VALUE.store(3332, Relaxed);
    LATENCY.store(1, Relaxed);
    PUBLISH.store(true, Relaxed);
    assert_eq!(readings(), [(1, 600)], "fresh snapshot disappeared");
    NOW.fetch_add(30_000, Relaxed);
    assert_eq!(readings(), [(1, 600)]);
    NOW.fetch_add(1, Relaxed);
    assert!(readings().is_empty());

    LATENCY.store(50, Relaxed);
    VALUE.store(2732, Relaxed);
    zones::sample();
    NOW.fetch_add(120_000, Relaxed);
    assert_eq!(readings(), [(1, 0)]);
    NOW.fetch_add(1, Relaxed);
    assert!(readings().is_empty());

    zones::sample();
    VALUE.store(0, Relaxed);
    NOW.fetch_add(60_000, Relaxed);
    zones::sample();
    assert!(readings().is_empty());
    VALUE.store(2722, Relaxed);
    NOW.fetch_add(60_000, Relaxed);
    zones::sample();
    assert_eq!(readings(), [(1, -10)]);
}
