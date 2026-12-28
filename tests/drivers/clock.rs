//! rustc --edition 2021 --test tests/drivers/clock.rs
//! The clock of programs must go on when the old timer stops.
#![allow(dead_code)]
use std::sync::atomic::{AtomicU32, Ordering};

static PERIODIC: AtomicU32 = AtomicU32::new(0);

#[macro_export]
macro_rules! serial_verbose_println {
    ($($t:tt)*) => {{ let _ = format!($($t)*); }};
}
#[macro_export]
macro_rules! serial_println {
    ($($t:tt)*) => {{ let _ = format!($($t)*); }};
}
#[path = "../../kernel/src/arch/x86/pit.rs"]
pub mod pit;
mod arch {
    pub mod x86 {
        pub use crate::pit;
        pub mod port {
            pub unsafe fn inb(_: u16) -> u8 {
                0
            }
            pub unsafe fn outb(_: u16, _: u8) {}
            pub unsafe fn inl(_: u16) -> u32 {
                0
            }
        }
        pub mod cpuid {
            pub fn hypervisor_tsc_hz() -> Option<u64> {
                Some(2_000_000_000)
            }
            pub fn cpuid(_: u32, _: u32) -> (u32, u32, u32, u32) {
                (0, 0, 0, 0)
            }
        }
    }
}
mod drivers {
    pub mod boot_console {
        pub fn tick_spinner_irq() {}
    }
    pub mod textcon {
        pub fn tick_blink() {}
    }
    pub mod input {
        pub mod keyboard {
            pub fn tick() {
                crate::PERIODIC.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
}
mod task {
    pub mod scheduler {
        pub fn schedule_tick() {}
    }
}

#[test]
fn clock_goes_on_without_the_old_timer() {
    pit::calibrate_tsc();
    pit::tick();
    let before = pit::real_ms_since_boot();
    // No further interrupt of the old timer
    std::thread::sleep(std::time::Duration::from_millis(60));
    assert!(pit::real_ms_since_boot() > before + 20);

    // Its periodic work moves to the local timer, but only while it is silent
    pit::backup();
    assert_eq!(PERIODIC.load(Ordering::Relaxed), 0);
    std::thread::sleep(std::time::Duration::from_millis(400));
    pit::backup();
    assert_eq!(PERIODIC.load(Ordering::Relaxed), 1);
    pit::tick();
    pit::backup();
    assert_eq!(PERIODIC.load(Ordering::Relaxed), 1);

    let readers: Vec<_> = (0..4)
        .map(|_| std::thread::spawn(|| (0..100_000).fold(0, |last, _| {
            let now = pit::real_ms_since_boot();
            assert!(now >= last);
            now
        })))
        .collect();
    readers.into_iter().for_each(|r| { r.join().unwrap(); });
}
