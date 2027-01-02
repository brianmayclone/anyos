//! The name of a device before any driver package for it is there: what its
//! driver calls it, what the device says itself, or what its numbers tell.
use crate::products;
use alloc::string::String;
use anyos_std::sys;

/// `at` is the place as in `sys::DriverTarget`. None if nothing is known there.
pub fn name(at: [u8; 3]) -> Option<String> {
    let driver = sys::windows_driver_status(at).map(|[name, _]| name);
    if let Some(name) = driver.filter(|name| !name.trim().is_empty()) {
        return Some(name);
    }
    if at[0] == 0xff {
        let all = sys::usb_interfaces().unwrap_or_default();
        let own = all.into_iter().find(|u| u.address == at[1] && u.driver_target().is_some())?;
        // The word alone says no more than the class.
        return Some(own.name).filter(|name| !matches!(name.trim(), "" | "Bluetooth"));
    }
    let all = sys::pci_devices().unwrap_or_default();
    all.iter().find(|p| [p.bus, p.device, p.function] == at).map(products::spoken)
}
