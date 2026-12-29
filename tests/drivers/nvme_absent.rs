// SPDX-License-Identifier: MIT
//! Run on a SATA-only guest to check for spurious NVMe sensor entries.
#![no_std]
#![no_main]
anyos_std::entry!(main);

fn main() {
    for _ in 0..5 {
        let readings = anyos_std::sys::thermal_read(64);
        assert!(readings.iter().all(|sensor| sensor.src_type != 6));
        anyos_std::process::sleep(100);
    }
    anyos_std::println!("PASS no NVMe sensor on SATA");
}
