// SPDX-License-Identifier: MIT
//! Run on a guest with one NVMe system drive.
#![no_std]
#![no_main]
anyos_std::entry!(main);

fn main() {
    for _ in 0..5 {
        let readings = anyos_std::sys::thermal_read(64);
        let mut drives = readings.iter().filter(|s| s.src_type == 6);
        if let Some(sensor) = drives.next() {
            assert_eq!(sensor.src_id, 0);
            assert!(drives.next().is_none());
            assert!((-500..=1500).contains(&sensor.temp_x10));
            anyos_std::println!("PASS NVMe temperature disk 0 tenths {}", sensor.temp_x10);
            return;
        }
        anyos_std::process::sleep(100);
    }
    anyos_std::process::exit(1)
}
