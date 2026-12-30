// SPDX-License-Identifier: MIT
//! Run the kernel's sensor inventory against simulated CPUID, PCI and MSR reads.
//! There is no hardware access. Run with rustc --edition 2021 --test tests/power/thermal.rs.
#![allow(dead_code)]
extern crate alloc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

#[macro_export]
macro_rules! serial_verbose_println {
    ($($arg:tt)*) => {};
}

#[path = "../../kernel/src/drivers"]
mod inventory {
    pub mod thermal;
}
use inventory::thermal;

mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(v: T) -> Self {
                Self(std::sync::Mutex::new(v))
            }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.try_lock().unwrap()
            }
        }
    }
}

static MILLIS: AtomicU32 = AtomicU32::new(1);
static SIGNATURE: AtomicU32 = AtomicU32::new(0);
static VENDOR: AtomicU32 = AtomicU32::new(0x1022);
static RAW: AtomicU32 = AtomicU32::new(0);
static SELECTS: AtomicU32 = AtomicU32::new(0);
static PACKAGE: AtomicU32 = AtomicU32::new(0);
const INTEL: u32 = 0xb06a2;

mod arch {
    pub mod x86 {
        pub mod cpuid {
            use super::super::super::*;
            pub fn cpuid(leaf: u32, _: u32) -> (u32, u32, u32, u32) {
                let sig = SIGNATURE.load(Relaxed);
                match leaf {
                    0 if sig == INTEL => (6, 0x756e6547, 0x6c65746e, 0x49656e69),
                    0 => (6, 0x68747541, 0x444d4163, 0x69746e65),
                    1 => (sig, 0, 0, 0),
                    6 if sig == INTEL => (65, 0, 0, 0),
                    _ => panic!("unexpected leaf"),
                }
            }
        }
        pub mod power {
            pub mod msr {
                use crate::{Relaxed, INTEL, PACKAGE, SIGNATURE};
                pub unsafe fn read(msr: u32) -> Option<u64> {
                    assert_eq!(SIGNATURE.load(Relaxed), INTEL);
                    match msr {
                        0x1a2 => Some(100 << 16),
                        0x1b1 => Some(PACKAGE.load(Relaxed) as u64),
                        0x19c => Some(0x8032_0000),
                        _ => panic!("unexpected MSR"),
                    }
                }
            }
        }
        pub mod acpi_pm {
            pub mod zones {
                pub fn temperatures() -> std::iter::Empty<(u8, i32)> {
                    std::iter::empty()
                }
            }
        }
        pub mod pit {
            pub fn real_ms_since_boot() -> u64 {
                crate::MILLIS.load(crate::Relaxed) as u64
            }
        }
    }
}

mod drivers {
    pub mod pci {
        use crate::{Relaxed, RAW, SELECTS, SIGNATURE, VENDOR};
        pub struct PciDevice;
        pub fn pci_config_read16(b: u8, d: u8, f: u8, o: u8) -> u16 {
            let at = if SIGNATURE.load(Relaxed) == 0x0060_0f20 {
                (0, 24, 3, 0)
            } else {
                (0, 0, 0, 0)
            };
            assert_eq!((b, d, f, o), at);
            VENDOR.load(Relaxed) as u16
        }
        pub fn pci_config_write32(b: u8, d: u8, f: u8, o: u8, v: u32) {
            assert_eq!(VENDOR.load(Relaxed), 0x1022);
            assert_eq!((b, d, f, o, v), (0, 0, 0, 0x60, 0x59800));
            SELECTS.fetch_add(1, Relaxed);
        }
        pub fn pci_config_read32(b: u8, d: u8, f: u8, o: u8) -> u32 {
            assert_eq!(VENDOR.load(Relaxed), 0x1022);
            assert!(matches!((b, d, f, o), (0, 0, 0, 0x64) | (0, 24, 3, 0xa4)));
            RAW.load(Relaxed)
        }
    }
    pub mod smbus {
        pub fn init(_: &[super::pci::PciDevice]) {}
        pub fn quick_write(_: u8) -> bool {
            false
        }
        pub fn read_word(_: u8, _: u8) -> Option<u16> {
            None
        }
    }
    pub mod storage {
        pub mod nvme {
            pub fn disks() -> std::iter::Empty<u8> {
                std::iter::empty()
            }
            pub fn temperature(_: u8) -> Option<i32> {
                None
            }
            pub fn request_temperatures() {}
        }
    }
    pub mod comet {
        pub fn temperature() -> Option<i32> {
            None
        }
        pub fn processor_temperature() -> Option<i32> {
            None
        }
    }
}

fn readings() -> Vec<i32> {
    thermal::read_all()
        .into_iter()
        .map(|r| r.temp_c_x10)
        .collect()
}

#[cfg_attr(not(amd_edge), test)]
fn inventory_recovers_after_missing_sample() {
    for sig in [0x0080_0f82, 0x00a0_0f10, 0x00b4_0f40, 0x0060_0f20] {
        SIGNATURE.store(sig, Relaxed);
        RAW.store(0, Relaxed);
        SELECTS.store(0, Relaxed);
        thermal::init(&[]);
        assert!(readings().is_empty());
        RAW.store(400 << 21, Relaxed);
        assert_eq!(readings(), [500], "missing after invalid first sample");
        assert_eq!(thermal::read_cpu_temp(), Some(500));
        assert_eq!(
            SELECTS.load(Relaxed),
            if sig == 0x0060_0f20 { 0 } else { 3 }
        );
        RAW.store(u32::MAX, Relaxed);
        assert!(readings().is_empty());
        RAW.store(480 << 21, Relaxed);
        assert_eq!(readings(), [600]);
        VENDOR.store(0xffff, Relaxed);
        assert!(readings().is_empty());
        thermal::init(&[]);
        VENDOR.store(0x1022, Relaxed);
        assert!(readings().is_empty());
    }
    SIGNATURE.store(INTEL, Relaxed);
    thermal::init(&[]);
    assert_eq!(readings(), [500]);
    assert_eq!(thermal::read_package_dts(), None);
    PACKAGE.store(0x8028_0000, Relaxed);
    assert_eq!(readings(), [600]);
    assert_eq!(thermal::read_package_dts(), Some(600));
}

#[cfg(amd_edge)]
#[no_mangle]
extern "C" fn ak_gpu_temperature(pci: u32, tenths: i32) {
    thermal::cards::report(pci, tenths);
}

#[cfg(amd_edge)]
#[test]
fn amd_edge_expiry_and_cpu_recovery() {
    // Run both in sequence because they share the global inventory.
    inventory_recovers_after_missing_sample();
    unsafe extern "C" {
        fn sample_card(function: u8, value: u32, millis: u64);
    }
    let sample = |function, value, ms| {
        MILLIS.store(ms, Relaxed);
        unsafe { sample_card(function, value, ms.into()) };
    };
    let cards = || {
        thermal::read_all()
            .into_iter()
            .filter_map(|r| match r.source {
                thermal::ThermalSource::GraphicsCard(id) => Some((id, r.temp_c_x10)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    sample(1, 61_299, 100);
    sample(0, 48_700, 200);
    sample(1, 72_000, 5099);
    assert_eq!(cards(), [(0, 612), (1, 487)]);
    sample(1, 73_000, 5100);
    sample(0, u32::MAX, 20200);
    assert_eq!(cards(), [(0, 730), (1, 487)]);
    MILLIS.store(20201, Relaxed);
    assert_eq!(cards(), [(0, 730)]);
    MILLIS.store(25101, Relaxed);
    assert!(cards().is_empty());
    sample(0, 50_000, 25102);
    assert_eq!(cards(), [(1, 500)]);
    assert_eq!(thermal::read_cpu_temp(), Some(600));
}
