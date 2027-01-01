// SPDX-License-Identifier: MIT
//! Retry failed device sessions while the worker still owns the adapter.
use super::{microseconds, pause, pci, session, status, wifi, Remappers, FINAL, LOCATION, STOP};
use core::sync::atomic::Ordering;

pub(super) fn run(units: &Remappers<'_>) {
    let mut faults = 0;
    // STOP can arrive before first dispatch or during the final sleep.
    while !STOP.load(Ordering::Acquire) {
        let started = microseconds();
        // A blocked start has no device state to recover. PCI reset itself
        // changes power and interrupt settings even if no reset is available.
        let (why, attempted) = if !units.idle() {
            ("DMA remapping is active", false)
        } else if wifi::available() {
            ("another radio is in use", false)
        } else {
            (session(), true)
        };
        status(why);
        crate::serial_println!("WLAN: {}", why);
        if microseconds().wrapping_sub(started) > 60_000_000 {
            faults = 0;
        }
        faults += 1;
        if STOP.load(Ordering::Acquire) || matches!(why, FINAL | "firmware missing") {
            break;
        }
        if attempted {
            // The device may hang since an earlier system or driver.
            let device = LOCATION.lock().clone();
            let reset = device.is_some_and(|p| pci::reset(&p, pause));
            crate::serial_println!(
                "WLAN: adapter {}",
                if reset { "was reset" } else { "has no reset" }
            );
        }
        if faults > 3 {
            status("adapter does not work");
            break;
        }
        // Longer pauses each time, up to a minute
        for _ in 0..[1, 10, 60][faults.min(3) as usize - 1] * 10 {
            if STOP.load(Ordering::Acquire) {
                break;
            }
            pause(100);
        }
    }
}
