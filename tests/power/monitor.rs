// SPDX-License-Identifier: MIT
//! sysinfo(25) through the kernel monitor with simulated backend changes.
//! rustc --edition 2021 --test tests/power/monitor.rs
#![allow(dead_code)]
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

#[path = "../../kernel/src/arch/x86/power/monitor.rs"]
mod monitor;
#[path = "../../kernel/src/arch/x86/power/policy.rs"]
mod policy;

#[derive(Clone, Copy, PartialEq)]
enum PowerProfile {
    PowerSaver,
    Balanced,
    Performance,
}
impl PowerProfile {
    fn from_u32(value: u32) -> Option<Self> {
        assert_eq!(value, 1);
        Some(Self::Balanced)
    }
}

const MAX_CPUS: usize = 1;
static PROFILE_GENERATION: AtomicU32 = AtomicU32::new(0);
static CPU0_INTERVAL_MHZ: AtomicU32 = AtomicU32::new(2400);
static TEMP: AtomicU32 = AtomicU32::new(0);
static DRIVER: AtomicU32 = AtomicU32::new(0);
static READS: AtomicU32 = AtomicU32::new(0);
static FALLBACK_AFTER: AtomicU32 = AtomicU32::new(u32::MAX);
fn driver_kind() -> u32 {
    if READS.fetch_add(1, Relaxed) == FALLBACK_AFTER.load(Relaxed) {
        DRIVER.store(0, Relaxed);
    }
    match DRIVER.load(Relaxed) {
        5 => 3,
        n => n,
    }
}
fn active_profile() -> u32 {
    1
}
fn has_active_control() -> bool {
    !matches!(DRIVER.load(Relaxed), 0 | 4)
}
fn has_hypervisor() -> bool {
    DRIVER.load(Relaxed) == 4
}
fn has_hwp() -> bool {
    DRIVER.load(Relaxed) == 1
}
fn has_aperf() -> bool {
    DRIVER.load(Relaxed) != 0
}
mod amd {
    pub fn cppc() -> bool {
        super::DRIVER.load(super::Relaxed) == 5
    }
}
mod arch {
    pub mod hal {
        pub fn cpu_count() -> usize {
            1
        }
    }
    pub mod x86 {
        pub mod acpi_pm {
            pub struct Fadt {
                pub preferred_pm_profile: u8,
            }
            pub fn get_fadt() -> Option<Fadt> {
                None
            }
            pub fn power_sources() -> Option<[u32; 5]> {
                Some([0, 1, 1, 0, 0])
            }
            pub fn no_supply() -> bool {
                false
            }
        }
    }
}
mod task {
    pub mod scheduler {
        pub fn per_cpu_total_ticks(_: usize) -> u32 {
            0
        }
        pub fn per_cpu_idle_ticks(_: usize) -> u32 {
            0
        }
    }
}
mod drivers {
    pub mod thermal {
        pub fn read_cpu_temp() -> Option<i32> {
            Some(crate::TEMP.load(crate::Relaxed) as i32)
        }
    }
}

#[test]
fn report_uses_one_driver() {
    // Heat limits fixed clocks on mains even at normal load.
    for temp in [910, 600] {
        TEMP.store(temp, Relaxed);
        for driver in [2, 3, 1, 5, 4, 0] {
            DRIVER.store(driver, Relaxed);
            FALLBACK_AFTER.store(u32::MAX, Relaxed);
            let mut monitor = monitor::Monitor::new();
            monitor.sample(100);
            for after in [2, 3, 4, 5, 1] {
                DRIVER.store(driver, Relaxed);
                READS.store(0, Relaxed);
                FALLBACK_AFTER.store(after, Relaxed);
                let row = monitor::status();
                let fixed = matches!(driver, 2 | 3);
                let passive = matches!(driver, 0 | 4);
                let expected = if passive {
                    u32::MAX
                } else if fixed && temp == 600 {
                    2
                } else {
                    1
                };
                assert_eq!(row[2], expected);
                assert_eq!(
                    row[6],
                    (fixed && temp == 910) as u32,
                    "lost software limit during fallback"
                );
                assert_eq!(row[1], driver);
                assert_eq!(row[5], if passive { i32::MIN as u32 } else { temp });
                assert_eq!(row[8], if driver == 0 { 0 } else { 2400 });
                assert_eq!(row[9] & 2 != 0, driver == 5);
            }
        }
    }
}
