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

// Both probes drive the same kernel monitor snapshot.
static FIXTURE: std::sync::Mutex<()> = std::sync::Mutex::new(());
const MAX_CPUS: usize = 2;
const MAINS: [u32; 5] = [1, 1, 1, 2, 60];
static SUPPLY: std::sync::Mutex<[u32; 5]> = std::sync::Mutex::new(MAINS);
static TOTAL: [AtomicU32; MAX_CPUS] = [const { AtomicU32::new(0) }; MAX_CPUS];
static IDLE: [AtomicU32; MAX_CPUS] = [const { AtomicU32::new(0) }; MAX_CPUS];
static PROFILE_GENERATION: AtomicU32 = AtomicU32::new(0);
static CPU0_INTERVAL_MHZ: AtomicU32 = AtomicU32::new(2400);
static TEMP: AtomicU32 = AtomicU32::new(0);
static DRIVER: AtomicU32 = AtomicU32::new(0);
static DISABLED: AtomicU32 = AtomicU32::new(0);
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
    DISABLED.load(Relaxed) == 0 && !matches!(DRIVER.load(Relaxed), 0 | 4)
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
            crate::MAX_CPUS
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
                Some(*crate::SUPPLY.lock().unwrap())
            }
            pub fn no_supply() -> bool {
                false
            }
        }
    }
}
mod task {
    pub mod scheduler {
        pub fn per_cpu_total_ticks(cpu: usize) -> u32 {
            crate::TOTAL[cpu].load(crate::Relaxed)
        }
        pub fn per_cpu_idle_ticks(cpu: usize) -> u32 {
            crate::IDLE[cpu].load(crate::Relaxed)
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
    let _guard = FIXTURE.lock().unwrap();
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

            if !matches!(driver, 0 | 4) {
                // A failed MSR access can disable control between two samples.
                FALLBACK_AFTER.store(u32::MAX, Relaxed);
                DISABLED.store(1, Relaxed);
                let row = monitor::status();
                assert_eq!(row[1], 0, "stale active driver during fallback");
                assert_eq!(row[2], u32::MAX);
                assert_eq!(row[6], 0);
                assert_eq!(row[9] & 2 != 0, driver == 5);
                assert_eq!(
                    row[5],
                    i32::MIN as u32,
                    "stale CPU temperature during fallback"
                );
                DRIVER.store(0, Relaxed);
                DISABLED.store(0, Relaxed);
                for round in 0..=10 {
                    let row = monitor::status();
                    assert_eq!(row[1], 0);
                    assert_eq!(row[2], u32::MAX);
                    assert_eq!(
                        row[5],
                        i32::MIN as u32,
                        "stale CPU temperature at round {round}"
                    );
                    assert_eq!(row[6], 0);
                    monitor.sample(100);
                }
            }
        }
    }
}

#[test]
fn busiest_cpu_controls_idle_and_boost_across_missing_samples() {
    let _guard = FIXTURE.lock().unwrap();
    for driver in [1, 2, 3, 5] {
        DRIVER.store(driver, Relaxed);
        FALLBACK_AFTER.store(u32::MAX, Relaxed);
        TEMP.store(600, Relaxed);
        TOTAL[1].store(u32::MAX - 49, Relaxed);
        IDLE[1].store(u32::MAX - 49, Relaxed);
        let mut monitor = monitor::Monitor::new();
        let mut sample = |deltas: [(u32, u32); 2], load, band| {
            for (cpu, (total, idle)) in deltas.into_iter().enumerate() {
                TOTAL[cpu].fetch_add(total, Relaxed);
                IDLE[cpu].fetch_add(idle, Relaxed);
            }
            monitor.sample(100);
            let row = monitor::status();
            assert_eq!((row[1], row[3], row[4], row[7]), (driver, 1, load, band));
            // Balanced on mains. Fixed clocks already request their top level.
            assert_eq!(
                row[2],
                if band == 2 || matches!(driver, 2 | 3) {
                    2
                } else {
                    1
                }
            );
        };
        let quiet = [(100, 100), (100, 90)];
        let missing = [(49, 0), (100, 101)];
        for _ in 0..9 {
            sample(quiet, 10, 0);
        }
        sample(missing, u32::MAX, 0);
        for _ in 0..9 {
            sample(quiet, 10, 0);
        }
        sample(quiet, 10, 1);
        sample(missing, u32::MAX, 1);
        // A delayed sample on CPU 1 ends idle despite an incomplete CPU 0.
        sample([(49, 0), (300, 225)], 25, 0);
        let busy = [(100, 100), (100, 25)];
        sample(busy, 75, 0);
        sample(busy, 75, 0);
        sample(missing, u32::MAX, 0);
        sample(busy, 75, 0);
        sample(busy, 75, 0);
        sample(busy, 75, 2);
        for _ in 0..4 {
            sample([(100, 50), (100, 101)], 50, 2);
        }
        sample(quiet, 10, 0);
    }
}

#[test]
fn supply_expiry_preserves_battery_saving_but_drops_mains_boost() {
    let _guard = FIXTURE.lock().unwrap();
    // power_sources() preserves the slot count after 20 s without a refresh.
    let expired = [1, u32::MAX, u32::MAX, u32::MAX, u32::MAX];
    let battery = [1, 1, 0, 1, 60];
    for driver in [1, 2, 3, 5] {
        DRIVER.store(driver, Relaxed);
        FALLBACK_AFTER.store(u32::MAX, Relaxed);
        TEMP.store(600, Relaxed);
        let mut monitor = monitor::Monitor::new();
        let mut sample = |supply, busy: bool| {
            *SUPPLY.lock().unwrap() = supply;
            TOTAL[0].fetch_add(100, Relaxed);
            if !busy {
                IDLE[0].fetch_add(100, Relaxed);
            }
            let before = PROFILE_GENERATION.load(Relaxed);
            monitor.sample(100);
            let row = monitor::status();
            let updates = PROFILE_GENERATION.load(Relaxed).wrapping_sub(before);
            (row[3], row[7], row[2], updates)
        };
        let fixed = matches!(driver, 2 | 3);
        let normal = if fixed { 2 } else { 1 };
        for _ in 0..10 {
            sample(MAINS, false);
        }
        assert_eq!(sample(battery, false), (2, 1, 0, 1));
        // Keep the idle request without scheduling another profile update.
        assert_eq!(sample(expired, false), (2, 1, 0, 0));
        assert_eq!(sample(MAINS, false), (1, 1, normal, 1));
        assert_eq!(sample(MAINS, true), (1, 0, normal, 1));
        assert_eq!(sample(MAINS, true), (1, 0, normal, 0));
        assert_eq!(sample(MAINS, true), (1, 2, 2, 1));
        // Unknown supply cancels the adaptive boost even under sustained load.
        assert_eq!(sample(expired, true), (0, 2, normal, 1));
        assert_eq!(sample(expired, true), (0, 2, normal, 0));
        assert_eq!(sample(MAINS, true), (1, 2, 2, 1));
    }
}
