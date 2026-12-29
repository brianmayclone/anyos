// SPDX-License-Identifier: MIT
//! QEMU system NVMe and vmd.py --smart reject-first or late-first. No other sensor readers.
#![no_std]
#![no_main]
anyos_std::entry!(main);

fn sample() -> (Option<u8>, Option<u8>) {
    let mut fixed = None;
    let mut recovered = None;
    for sensor in anyos_std::sys::thermal_read(64).iter().filter(|s| s.src_type == 6) {
        let slot = match sensor.temp_x10 {
            499 => &mut fixed,
            279 => &mut recovered,
            _ => panic!("unexpected temperature or failed SMART payload"),
        };
        assert!(slot.replace(sensor.src_id).is_none());
    }
    (fixed, recovered)
}

fn main() {
    // A plausible 300 K payload with an error or late completion must stay hidden.
    let mut direct = None;
    for _ in 0..10 {
        let (fixed, other) = sample();
        assert!(other.is_none());
        if let Some(id) = direct {
            assert_eq!(fixed, Some(id));
        }
        direct = fixed;
        anyos_std::process::sleep(100);
    }
    let id = direct.unwrap();
    anyos_std::process::sleep(11_000);
    // Poll from 12 s onwards, while the delayed first request still owns
    // its buffer. After 14 s only the second command may supply a value.
    for _ in 0..50 {
        let (fixed, other) = sample();
        assert_eq!(fixed, Some(id));
        if let Some(second) = other {
            assert_ne!(second, id);
            anyos_std::println!("PASS NVMe recovery disk {} 499, disk {} absent then 279 tenths", id, second);
            return;
        }
        anyos_std::process::sleep(100);
    }
    anyos_std::process::exit(1)
}
