// SPDX-License-Identifier: MIT
//! Private VM only. QEMU NVMe system drive and vmd.py --smart reset-first
//! with a 128 MiB model disk starting with VMD-RESET. No other sensor readers.
#![no_std]
#![no_main]
use anyos_std::{process, sys};
anyos_std::entry!(main);

fn main() {
    let mut list = [0; 64 * 64];
    let count = sys::disk_list(&mut list) as usize;
    assert!((1..=64).contains(&count));
    let mut models = list.chunks_exact(64).take(count).filter(|d| {
        d[2] == 255 && d[4] == 7 && d[16..24] == 262144u64.to_le_bytes()
    });
    let model = models.next().unwrap();
    assert!(models.next().is_none());
    let mut sector = [0; 512];
    assert_eq!(sys::disk_read(model[0] as u32, 0, 1, &mut sector), 1);
    assert_eq!(&sector[..9], b"VMD-RESET");

    // Leave the first SMART command pending and force an I/O timeout.
    assert!(!sys::thermal_read(64).iter().any(|s| s.src_type == 6 && s.src_id == model[1]));
    sector.fill(0);
    assert_eq!(sys::disk_read(model[0] as u32, 0, 1, &mut sector), 1);
    assert_eq!(&sector[..9], b"VMD-RESET");

    for _ in 0..20 {
        let readings = sys::thermal_read(64);
        let mut fixed = false;
        let mut recovered = false;
        for sensor in readings.iter().filter(|s| s.src_type == 6) {
            if sensor.src_id == model[1] {
                assert_eq!(sensor.temp_x10, 279);
                recovered = true;
            } else {
                assert_eq!(sensor.temp_x10, 499);
                fixed = true;
            }
        }
        if fixed && recovered {
            anyos_std::println!("PASS NVMe reset disk {} 279, other disk 499 tenths", model[1]);
            return;
        }
        process::sleep(100);
    }
    process::exit(1)
}
