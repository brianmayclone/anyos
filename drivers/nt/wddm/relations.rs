// SPDX-License-Identifier: MIT
//! PnP requests for the fixed PCI display device. Drivers can invalidate
//! their own child list at dispatch level. Queries run in the control thread.
use super::adapter;
use core::sync::atomic::Ordering;

const BUS_RELATIONS: u32 = 0;

/// DEVICE_CAPABILITIES bitfield. The PCI list keeps its PDOs for the life
/// of the kernel and has neither an eject mechanism nor removable slots.
pub(super) fn fixed_capabilities(flags: u32) -> u32 {
    const EJECT_SUPPORTED: u32 = 1 << 3;
    const REMOVABLE: u32 = 1 << 4;
    const WARM_EJECT_SUPPORTED: u32 = 1 << 16;
    flags & !(EJECT_SUPPORTED | REMOVABLE | WARM_EJECT_SUPPORTED)
}

// IoRequestDeviceEject returns void. No fixed PCI device is eligible, so
// never initiate a driver unload, bus reset or synthetic removal here.
pub(crate) extern "win64" fn eject(_pdo: u64) {}

pub(crate) extern "win64" fn invalidate(pdo: u64, relation: u32) {
    if relation != BUS_RELATIONS || pdo == 0 { return; }
    let Some(a) = adapter::current() else { return };
    if a.object != pdo || a.host.domain.dead() { return; }
    a.changed.store(true, Ordering::Release);
}
