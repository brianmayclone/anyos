// SPDX-License-Identifier: BSD-3-Clause
use crate::arch::x86::{acpi::AcpiInfo, pad_host::DeviceMapping};
use alloc::borrow::Cow;

// During boot the platform may have left DMA remapping enabled. LowIdentity
// describes physical allocation, not the requester translation policy.
// Inspect every remapping unit advertised by the validated DMAR table.
// Reject unfamiliar topology or live translation rather than submitting raw
// physical addresses to an unknown domain. No remapper registers are written.
pub(crate) fn identity_dma_available(acpi: Option<&AcpiInfo>) -> bool {
    Remappers::new(acpi).is_some_and(|units| units.idle())
}

// Save validated register locations only. A worker that outlives boot must
// sample the live translation state again, never cache a successful result.
#[derive(Clone)]
pub(crate) struct Remappers<'a> {
    intel: Option<Cow<'a, [u64]>>,
    amd: Option<u64>,
}
impl<'a> Remappers<'a> {
    pub(crate) fn new(acpi: Option<&'a AcpiInfo>) -> Option<Self> {
        let acpi = acpi?;
        if !acpi.dma_tables_complete {
            return None;
        }
        let intel = match &acpi.dmar_registers {
            Some(result) => Some(Cow::Borrowed(result.as_ref().ok()?.as_slice())),
            None => None,
        };
        let amd = match &acpi.ivrs {
            Some(result) => Some(result.as_ref().ok()?.unit.registers),
            None => None,
        };
        Some(Self { intel, amd })
    }
    /// Why drivers may not use physical addresses, for the log and the device list
    pub(crate) fn obstacle(acpi: Option<&AcpiInfo>) -> &'static str {
        let Some(acpi) = acpi else { return "the computer has no ACPI tables" };
        if !acpi.dma_tables_complete {
            return "an ACPI table cannot be read";
        }
        match (&acpi.dmar_registers, &acpi.ivrs) {
            (Some(Err(why)), _) => why,
            (_, Some(Err(why))) => why,
            _ => "DMA remapping stays switched on",
        }
    }
    pub(crate) fn into_owned(self) -> Remappers<'static> {
        Remappers {
            intel: self.intel.map(|v| Cow::Owned(v.into_owned())),
            amd: self.amd,
        }
    }
    pub(crate) fn idle(&self) -> bool {
        if let Some(registers) = &self.intel {
            if !crate::arch::x86::vtd::all_units_idle(registers, |base| {
                let mapping = DeviceMapping::new(base, 4096)?;
                Some(crate::arch::x86::vtd::status(&mapping))
            }) {
                return false;
            }
        }
        if let Some(base) = self.amd {
            let Some(mapping) = DeviceMapping::new(base, 4096) else {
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
}
