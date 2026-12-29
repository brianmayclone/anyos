// SPDX-License-Identifier: MIT
//! QEMU system NVMe (323 K) plus a VMD model starting at 300 K,
//! increasing by one kelvin per SMART command. No other sensor readers.
#![no_std]
#![no_main]
anyos_std::entry!(main);

fn sample() -> (u8, u8, i32) {
    for _ in 0..10 {
        let readings = anyos_std::sys::thermal_read(64);
        let mut fixed = None;
        let mut changing = None;
        for sensor in readings.iter().filter(|s| s.src_type == 6) {
            let value = sensor.temp_x10;
            if value == 499 {
                assert!(fixed.replace(sensor.src_id).is_none());
            } else {
                assert!(changing.replace((sensor.src_id, value)).is_none());
            }
        }
        if let (Some(a), Some((b, value))) = (fixed, changing) {
            assert_ne!(a, b);
            return (a, b, value);
        }
        anyos_std::process::sleep(100);
    }
    anyos_std::process::exit(1)
}

fn main() {
    let (a, b, first) = sample();
    assert_eq!(first, 269);
    anyos_std::process::sleep(12_000);
    // Trigger refresh, then collect the delayed completion.
    let _ = sample();
    anyos_std::process::sleep(200);
    assert_eq!(sample(), (a, b, 279));
    anyos_std::println!("PASS NVMe pair disk {} 499, disk {} 269 to 279 tenths", a, b);
}
