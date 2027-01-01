// SPDX-License-Identifier: MIT
//! Publish the PCI binding before dispatch and undo it if dispatch fails.
use super::{
    hal, pause, pci, rested, resume, same_device, scheduler, status, uses, worker, Bound, Box,
    CStr, Remappers, LOCATION, RESTING, STATUS, STOP, UNITS,
};

use core::sync::atomic::{AtomicU64, Ordering};

// Only accessed under LOCATION. An older caller may still be asleep when
// the same PCI function has already been claimed and stopped again.
static REQUEST: AtomicU64 = AtomicU64::new(0);

/// End the built-in driver so that another one can have the device.
pub(crate) fn stop(p: &pci::PciDevice) -> bool {
    let request = {
        let location = LOCATION.lock();
        if !location.as_ref().is_some_and(|l| same_device(l, p)) {
            return true;
        }
        STOP.store(true, Ordering::Release);
        REQUEST.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
    };
    for _ in 0..150 {
        if !uses(p) {
            return true;
        }
        pause(100);
    }
    let location = LOCATION.lock();
    if !location.as_ref().is_some_and(|l| same_device(l, p)) {
        return true;
    }
    if REQUEST.load(Ordering::Relaxed) == request {
        STOP.store(false, Ordering::Release);
    }
    false
}

pub(super) fn start(
    device: pci::PciDevice,
    name: &'static CStr,
    units: Option<Remappers<'static>>,
) -> bool {
    let name = name.to_str().unwrap_or("WLAN");
    // A competing probe must not replace the active adapter's status,
    // even when it could not discover its own DMA topology.
    let mut location = LOCATION.lock();
    if location.is_some() {
        return false;
    }
    let Some(units) = units else {
        *STATUS.lock() = (name, "DMA topology unavailable");
        return false;
    };
    *STATUS.lock() = (name, "starting");
    *UNITS.lock() = Some(units);
    *location = Some(device.clone());
    drop(location);
    hal::register_pci_binding(Box::new(Bound(name)), device);
    if scheduler::spawn_worker(worker, 50, "wlan") == 0 {
        status("worker allocation failed");
        release();
        return false;
    }
    true
}

pub(super) fn release() {
    // Keep the claim visible to stop() through HAL removal. The next
    // worker must never race removal of the previous binding.
    let device = LOCATION.lock().clone();
    if let Some(device) = device {
        hal::unregister_pci_binding(&device);
        let mut location = LOCATION.lock();
        STOP.store(false, Ordering::Release);
        *location = None;
    }
}

// Snapshot the same binding that published the DMA topology. Another
// adapter can run and replace UNITS before the late wake callback.
pub(crate) fn rest() {
    let saved = {
        let location = LOCATION.lock();
        location
            .as_ref()
            .and_then(|device| UNITS.lock().clone().map(|units| (device.clone(), units)))
    };
    // A repeated callback after the worker exited has no new binding
    // to save. Keep the existing snapshot until wake consumes it.
    if let Some((device, units)) = saved {
        stop(&device);
        *RESTING.lock() = Some((device, units));
    }
}

pub(crate) fn wake() {
    let saved = RESTING.lock().take();
    if let Some((device, units)) = saved.filter(|_| rested()) {
        resume(&device, Some(units));
    }
}
