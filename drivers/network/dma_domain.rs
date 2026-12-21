// SPDX-License-Identifier: BSD-3-Clause
use crate::arch::x86::{acpi::AcpiInfo, pad_host::DeviceMapping};

// During boot the platform may have left DMA remapping enabled. LowIdentity
// describes physical allocation, not the requester translation policy.
// Inspect every remapping unit advertised by the validated DMAR table.
// Reject unfamiliar topology or live translation rather than submitting raw
// physical addresses to an unknown domain. No remapper registers are written.
pub(super) fn identity_dma_available(acpi: Option<&AcpiInfo>) -> bool {
    let Some(acpi) = acpi else { return false };
    if !acpi.dma_tables_complete {
        return false;
    }
    if let Some(result) = &acpi.dmar_registers {
        let Ok(registers) = result else { return false };
        if !crate::arch::x86::vtd::all_units_idle(registers, |base| {
            let mapping = DeviceMapping::new(base, 4096)?;
            Some(unsafe { ((mapping.base() + 0x1c) as *const u32).read_volatile() })
        }) {
            return false;
        }
    }
    if let Some(result) = &acpi.ivrs {
        let Ok(scope) = result else { return false };
        let Some(mapping) = DeviceMapping::new(scope.unit.registers, 4096) else {
            return false;
        };
        // AMD-Vi control: IommuEn.
        let control = unsafe { ((mapping.base() + 0x18) as *const u64).read_volatile() };
        if control == u64::MAX || control & 1 != 0 {
            return false;
        }
    }
    true
}
