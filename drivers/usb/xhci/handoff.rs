// SPDX-License-Identifier: MIT
use super::*;

/// The firmware may use the controller for its own keyboard support.
pub(super) fn take_from_firmware(mmio_base: u64, hccparams1: u32) -> bool {
    // ── BIOS hand-off (XHCI_USBLEGSUP) ───────────────────────────
    // Walk the xHCI Extended Capability list looking for USBLEGSUP (ID=1)
    let xecp = ((hccparams1 >> 16) & 0xFFFF) as u32;
    if xecp != 0 {
        let mut cap_ptr = mmio_base + (xecp * 4) as u64;
        for _ in 0..32 {
            if cap_ptr + 4 > mmio_base + XHCI_MMIO_PAGES as u64 * 4096 {
                crate::serial_println!("  xHCI: capability outside MMIO window");
                return false;
            }
            let cap = rd32(cap_ptr, 0);
            if cap == u32::MAX { return false; }
            let cap_id = cap & 0xFF;
            if cap_id == 0 {
                return true;
            }
            if cap_id == 1 {
                // The firmware must not go on using the ports behind our back.
                let suppress_smi = cap_ptr + 8 <= mmio_base + XHCI_MMIO_PAGES as u64 * 4096;
                if cap & legacy::BIOS_OWNED != 0 {
                    crate::serial_verbose_println!("  xHCI: requesting BIOS hand-off");
                    wr32(cap_ptr, 0, cap | legacy::OS_OWNED);
                    for _ in 0..200 {
                        let v = rd32(cap_ptr, 0);
                        if v & legacy::BIOS_OWNED == 0 {
                            break;
                        }
                        settle_ms(10);
                    }
                    if rd32(cap_ptr, 0) & legacy::BIOS_OWNED != 0 {
                        crate::serial_println!("  xHCI: BIOS hand-off timeout");
                        return false;
                    }
                }
                let mut support = rd32(cap_ptr, 0);
                if support & 0xff != 1 || support & legacy::BIOS_OWNED != 0 {
                    return false;
                }
                if support & legacy::OS_OWNED == 0 {
                    wr32(cap_ptr, 0, support | legacy::OS_OWNED);
                    support = rd32(cap_ptr, 0);
                }
                if support & 0xff != 1
                    || support & (legacy::BIOS_OWNED | legacy::OS_OWNED) != legacy::OS_OWNED
                {
                    return false;
                }
                if suppress_smi {
                    let before = rd32(cap_ptr, 4);
                    if let Some(value) = legacy::disable_smi(support, before) {
                        wr32(cap_ptr, 4, value);
                        let after = rd32(cap_ptr, 4);
                        crate::serial_verbose_println!(
                            "  xHCI: legacy SMI before={:08x} after={:08x} disabled={}",
                            before, after, legacy::smi_disabled(after)
                        );
                    } else {
                        crate::serial_println!("  xHCI: legacy SMI suppression skipped (ownership or register)");
                    }
                }
                return true;
            }
            let next = (cap >> 8) & 0xFF;
            if next == 0 {
                return true;
            }
            cap_ptr += (next * 4) as u64;
        }
        return false;
    }
    true
}
