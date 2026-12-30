// SPDX-License-Identifier: MIT
use super::*;

pub(super) fn fresh(
    base: u64,
    op: u64,
    pci: &PciDevice,
    new: impl FnOnce(u32) -> ResultHC<XhciController>,
) -> Result<XhciController, StartError> {
    // The topology lock serializes workers, not physical slot changes.
    // Recheck the mapping before MMIO and after each long wait.
    if !hotplug::current(pci) {
        return Err(StartError::Retry);
    }
    let (bus, device, function) = (pci.bus, pci.device, pci.function);
    let command = || pci_config_read32(bus, device, function, 4) & 0xffff;
    // Wake may have lost memory decoding. Restore register access alone
    // and keep old DMA rings inaccessible until the reset completes.
    let wake = command();
    if wake == 0xffff {
        return Err(StartError::Retry);
    }
    if wake & 6 != 2 {
        pci_config_write32(bus, device, function, 4, (wake | 2) & !4);
        let decoded = command();
        if decoded & 6 != 2 || !hotplug::current(pci) {
            return Err(StartError::Retry);
        }
    }
    let slots = rd32(base, CAP_HCSPARAMS1);
    if slots == u32::MAX || slots as u8 == 0 {
        return Err(StartError::Retry);
    }
    let buffers = rd32(base, CAP_HCSPARAMS2);
    let hccparams1 = rd32(base, CAP_HCCPARAMS1);
    if buffers == u32::MAX || hccparams1 == u32::MAX {
        return Err(StartError::Retry);
    }
    let buffers = (buffers >> 21 & 31) << 5 | buffers >> 27 & 31;
    if !take_from_firmware(base, hccparams1) || !hotplug::current(pci) || !reset(op) {
        return Err(StartError::Retry);
    }
    let ctrl = new(buffers).map_err(|_| StartError::Retry)?;
    if !hotplug::current(pci) {
        return Err(StartError::Retry);
    }

    // Only publish DMA addresses after memory decoding and bus mastering
    // have been confirmed on the same function.
    let before = command();
    if before == 0xffff {
        return Err(StartError::Retry);
    }
    pci_config_write32(bus, device, function, 4, before | 6);
    let after = command();
    if after == 0xffff || after & 6 != 6 || !hotplug::current(pci) {
        return Err(StartError::Retry);
    }
    hotplug::start(pci, ctrl, |c| c.run(slots as u8, hccparams1))
}
