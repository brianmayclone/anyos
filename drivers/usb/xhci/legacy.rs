//! USB Legacy Support extended capability (xHCI 7.1.1 and 7.1.2).

pub(super) const BIOS_OWNED: u32 = 1 << 16;
pub(super) const OS_OWNED: u32 = 1 << 24;
const PRESERVE: u32 = (0x7 << 1) | (0xff << 5) | (0x7 << 17);
const EVENTS: u32 = 0x7 << 29;
const ENABLES: u32 = (1 << 0) | (1 << 4) | (0x7 << 13);

/// Construct a write to disable legacy SMIs and acknowledge status events.
/// Match Linux pci-quirks.c and xhci-ext-caps.h for the register masks.
pub(super) fn disable_smi(support: u32, control: u32) -> Option<u32> {
    if support & 0xff != 1 || support & (BIOS_OWNED | OS_OWNED) != OS_OWNED || control == u32::MAX {
        return None;
    }
    Some((control & PRESERVE) | EVENTS)
}

pub(super) fn smi_disabled(control: u32) -> bool {
    control != u32::MAX && control & ENABLES == 0
}
