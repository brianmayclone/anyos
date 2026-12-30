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
    if !Access::Firmware.set(pci) {
        return Err(StartError::Retry);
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
    if !take_from_firmware(base, hccparams1) || !Access::Reset.set(pci) || !reset(op) {
        return Err(StartError::Retry);
    }
    let ctrl = new(buffers).map_err(|_| StartError::Retry)?;
    if !Access::Run.set(pci) {
        return Err(StartError::Retry);
    }
    hotplug::start(pci, ctrl, |c| c.run(slots as u8, hccparams1))
}
