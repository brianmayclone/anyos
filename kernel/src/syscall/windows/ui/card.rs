// SPDX-License-Identifier: MIT

//! The graphics card that Windows programs are told about.

use crate::drivers::pci::PciDevice;

/// See `libwxeui::CAP_CARD`. Zero means that there is no such card or number.
pub(super) fn number(which: u32) -> u32 {
    let owner = crate::drivers::framebuffer::info().and_then(|fb| fb.gop_owner);
    number_of(&crate::drivers::pci::devices(), owner, which)
}

/// The card that shows the picture, otherwise the first one.
fn number_of(devices: &[PciDevice], owner: Option<(u8, u8, u8)>, which: u32) -> u32 {
    let mut cards = devices.iter().filter(|d| d.class_code == 3);
    let shown = cards.clone().find(|d| Some((d.bus, d.device, d.function)) == owner);
    let Some(card) = shown.or_else(|| cards.next()) else { return 0 };
    let pair = |vendor: u16, device: u16| u32::from(vendor) | u32::from(device) << 16;
    match which {
        0 => pair(card.vendor_id, card.device_id),
        1 => card.subsystem.map_or(0, |[vendor, device]| pair(vendor, device)),
        2 => u32::from(card.revision_id),
        _ => 0,
    }
}
