/// ACPI table parsing — finds LAPIC, I/O APIC, and processor information.
///
/// Searches for the RSDP, parses XSDT/RSDT, and extracts the MADT
/// (Multiple APIC Description Table) to enumerate processors and APICs.
use alloc::vec::Vec;

/// Information about a processor (Local APIC entry from MADT)
#[derive(Debug, Clone, Copy)]
pub struct ProcessorInfo {
    pub acpi_id: u32,
    pub apic_id: u8,
    pub enabled: bool,
}

/// Information about an I/O APIC (from MADT)
#[derive(Debug, Clone, Copy)]
pub struct IoApicInfo {
    pub id: u8,
    pub address: u32,
    pub gsi_base: u32,
}

/// Interrupt Source Override (from MADT)
#[derive(Debug, Clone, Copy)]
pub struct IsoInfo {
    pub bus: u8,
    pub source: u8, // ISA IRQ
    pub gsi: u32,   // Global System Interrupt
    pub flags: u16,
}

pub use crate::drivers::pci_msi::ecam::McfgSegment;

/// A malformed or ambiguous table must not be interpreted as absent.
pub(crate) type Vfct = Option<Result<Vec<u8>, &'static str>>;

/// Parsed ACPI information and the temporary VBIOS data for early GPU boot.
pub struct AcpiInfo {
    /// Physical base address of the Local APIC MMIO registers.
    pub lapic_address: u32,
    /// List of processors discovered in the MADT.
    pub processors: Vec<ProcessorInfo>,
    /// List of I/O APICs discovered in the MADT.
    pub io_apics: Vec<IoApicInfo>,
    /// Interrupt Source Overrides (ISA IRQ remappings).
    pub isos: Vec<IsoInfo>,
    /// PCIe ECAM segments (from MCFG table). Empty if no MCFG found.
    pub mcfg_segments: Vec<McfgSegment>,
    /// Complete, unambiguous single-segment table for a DMA owner.
    pub(crate) mcfg_trusted: bool,
    /// Validated VT-d register location or the reason this DMAR cannot be used.
    pub(crate) dmar: Option<super::vtd::Result<super::vtd::Unit>>,
    /// Read-only register bases for every validated VT-d remapping unit.
    pub(crate) dmar_registers: Option<Result<Vec<u64>, &'static str>>,
    pub(crate) ivrs: Option<super::amdvi::Result<super::amdvi::Scope>>,
    /// Every root child header was readable, so absent DMA tables are known absent.
    pub(crate) dma_tables_complete: bool,
    pub(crate) vfct: Vfct,
    pub(crate) tpm_supported: bool,
}

#[repr(C, packed)]
struct AcpiSdtHeader {
    signature: [u8; 4],
    length: u32,
    revision: u8,
    checksum: u8,
    oem_id: [u8; 6],
    oem_table_id: [u8; 8],
    oem_revision: u32,
    creator_id: u32,
    creator_revision: u32,
}

// MADT entry types
const MADT_LAPIC: u8 = 0;
const MADT_IOAPIC: u8 = 1;
const MADT_ISO: u8 = 2; // Interrupt Source Override
const MADT_LAPIC_NMI: u8 = 4;
const MADT_X2APIC: u8 = 9;

#[path = "../../../../drivers/platform/tpm2.rs"]
pub(crate) mod tpm2;
static TPM2_METHOD: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

pub fn tpm2_method() -> u32 {
    TPM2_METHOD.load(core::sync::atomic::Ordering::Acquire)
}

/// Limit early device table copies to the same 256 KiB budget as before.
const MAX_TABLE_SIZE: usize = 256 * 1024;

/// Discover ACPI tables and parse MADT for SMP information.
///
/// If `rsdp_hint` is non-zero, it is used as the physical address of the RSDP
/// (provided by the UEFI bootloader). Otherwise the BIOS ROM area is scanned.
pub fn init(rsdp_hint: u32) -> Option<AcpiInfo> {
    let (rsdp_phys, table_addrs) = super::acpi_pm::root_entries(rsdp_hint)?;
    crate::serial_verbose_println!(
        "  ACPI: RSDP at {:#x}, root has {} table entries",
        rsdp_phys,
        table_addrs.len()
    );

    let mut acpi_info: Option<AcpiInfo> = None;
    let mut mcfg_segments: Vec<McfgSegment> = Vec::new();
    let mut mcfg_trusted = None;
    let mut tpm_supported = None;
    let mut srat = Vec::new();
    let mut slit = Vec::new();
    let mut dmar = None;
    let mut dmar_registers = None;
    let mut ivrs = None;
    let mut dma_tables_complete = true;
    let mut vfct = None;

    // Some firmware leaves entries empty.
    for table_phys in table_addrs.into_iter().filter(|&t| t != 0) {
        // Retain the signature even for malformed lengths or checksums, so
        // a rejected DMA/VBIOS table cannot look like an absent one.
        let mut header = [0u8; core::mem::size_of::<AcpiSdtHeader>()];
        if super::acpi_pm::read_physical(table_phys, &mut header).is_none() {
            dma_tables_complete = false;
            continue;
        }
        let signature = &header[..4];
        if !matches!(
            signature,
            b"APIC" | b"TPM2" | b"SRAT" | b"SLIT" | b"VFCT" | b"IVRS" | b"DMAR" | b"MCFG"
        ) {
            continue;
        }
        let table_len = u32::from_le_bytes(header[4..8].try_into().unwrap());
        let bytes = if (header.len()..=MAX_TABLE_SIZE).contains(&(table_len as usize)) {
            super::acpi_pm::read_sdt(table_phys, &header, MAX_TABLE_SIZE)
        } else {
            None
        };
        let Some(bytes) = bytes else {
            match signature {
                b"MCFG" => {
                    mcfg_segments.clear();
                    mcfg_trusted = Some(false);
                }
                b"DMAR" => {
                    dmar = Some(Err("invalid DMAR table"));
                    dmar_registers = Some(Err("invalid DMAR table"));
                }
                b"IVRS" => ivrs = Some(Err("invalid IVRS table")),
                b"VFCT" => vfct = Some(Err("invalid VFCT table")),
                b"TPM2" => tpm_supported = Some(false),
                _ => {}
            }
            continue;
        };

        match signature {
            b"APIC" => {
                crate::serial_verbose_println!(
                    "  ACPI: MADT found at phys {:#x} (len={})",
                    table_phys, table_len
                );
                acpi_info = parse_madt(bytes.as_ptr() as u64, table_len);
            }
            b"TPM2" => {
                // Conflicting firmware descriptions must never trigger MMIO.
                tpm_supported = Some(tpm_supported.is_none() && (tpm2::standard_crb(&bytes) || tpm2::standard_fifo(&bytes)));
                if let Some(method) = tpm2::start_method(&bytes) {
                    TPM2_METHOD.store(method, core::sync::atomic::Ordering::Release);
                }
            }
            b"SRAT" => srat = bytes,
            b"SLIT" => slit = bytes,
            b"VFCT" => {
                // Keep the bounded copy until the PCI scan can match a VBIOS.
                vfct = Some(if vfct.is_some() {
                    Err("duplicate VFCT")
                } else {
                    crate::serial_verbose_println!("  ACPI: VFCT found (len={})", table_len);
                    Ok(bytes)
                });
            }
            b"IVRS" => {
                ivrs = Some(if ivrs.is_some() {
                    Err("duplicate IVRS")
                } else {
                    super::amdvi::parse(&bytes)
                });
            }
            b"DMAR" => {
                dmar_registers = Some(if dmar_registers.is_some() {
                    Err("duplicate DMAR")
                } else {
                    super::vtd::enumerate_registers(&bytes)
                });
                dmar = Some(if dmar.is_some() {
                    Err("duplicate DMAR")
                } else {
                    super::vtd::parse(&bytes)
                });
            }
            b"MCFG" => {
                crate::serial_verbose_println!(
                    "  ACPI: MCFG found at phys {:#x} (len={})",
                    table_phys, table_len
                );
                mcfg_segments = if mcfg_trusted.is_none() {
                    crate::drivers::pci_msi::ecam::parse(&bytes).unwrap_or_default()
                } else {
                    Vec::new()
                };
                mcfg_trusted = Some(matches!(mcfg_segments.as_slice(),
                    [McfgSegment { segment_group: 0, start_bus: 0, .. }]));
            }
            _ => {}
        }
    }

    crate::memory::numa::init(&srat, &slit);

    // Attach MCFG segments to acpi_info
    if let Some(ref mut info) = acpi_info {
        info.mcfg_segments = mcfg_segments;
        info.mcfg_trusted = mcfg_trusted == Some(true);
        if let Some(result) = dmar {
            crate::serial_verbose_println!("  ACPI: DMAR {:?}", result);
        }
        info.dmar = dmar;
        info.dmar_registers = dmar_registers;
        if let Some(result) = &ivrs {
            crate::serial_println!("[amd-vi] IVRS {:?}", result.as_ref().map(|s| s.unit));
        }
        info.ivrs = ivrs;
        info.dma_tables_complete = dma_tables_complete;
        info.vfct = vfct;
        info.tpm_supported = tpm_supported.unwrap_or(false);
    }

    if acpi_info.is_none() {
        crate::serial_verbose_println!("  ACPI: MADT not found");
    }
    acpi_info
}

/// Parse the MADT (Multiple APIC Description Table).
fn parse_madt(madt_virt: u64, table_len: u32) -> Option<AcpiInfo> {
    let header_size = core::mem::size_of::<AcpiSdtHeader>() as u64;

    if (table_len as u64) < header_size + 8 {
        return None;
    }
    // MADT has LAPIC address at offset 36 (header_size = 36 for SDT header)
    // Then flags at offset 40
    let lapic_address = unsafe { ((madt_virt + header_size) as *const u32).read_unaligned() };
    let _flags = unsafe { ((madt_virt + header_size + 4) as *const u32).read_unaligned() };

    crate::serial_verbose_println!("  ACPI: LAPIC address = {:#010x}", lapic_address);

    let mut processors = Vec::new();
    let mut io_apics = Vec::new();
    let mut isos = Vec::new();

    // Parse MADT entries starting at offset header_size + 8
    let entries_start = madt_virt + header_size + 8;
    let entries_end = madt_virt + table_len as u64;
    let mut off = entries_start;

    while off + 2 <= entries_end {
        let entry_type = unsafe { (off as *const u8).read() };
        let entry_len = unsafe { ((off + 1) as *const u8).read() } as u64;

        if entry_len < 2 || entry_len > entries_end - off {
            return None;
        }

        match entry_type {
            MADT_LAPIC => {
                if entry_len >= 8 {
                    let acpi_id = unsafe { ((off + 2) as *const u8).read() } as u32;
                    let apic_id = unsafe { ((off + 3) as *const u8).read() };
                    let flags = unsafe { ((off + 4) as *const u32).read_unaligned() };
                    let enabled = flags & 1 != 0;

                    processors.push(ProcessorInfo {
                        acpi_id,
                        apic_id,
                        enabled,
                    });
                    crate::serial_verbose_println!(
                        "  ACPI: Processor #{} APIC_ID={} enabled={}",
                        acpi_id,
                        apic_id,
                        enabled
                    );
                }
            }
            MADT_X2APIC if entry_len >= 16 => {
                let apic_id = unsafe { ((off + 4) as *const u32).read_unaligned() };
                let flags = unsafe { ((off + 8) as *const u32).read_unaligned() };
                let acpi_id = unsafe { ((off + 12) as *const u32).read_unaligned() };
                // Some firmware describes even low APIC IDs with type 9.
                // Our MMIO xAPIC cannot address ID 255 or above.
                if apic_id < 255 {
                    processors.push(ProcessorInfo {
                        acpi_id,
                        apic_id: apic_id as u8,
                        enabled: flags & 1 != 0,
                    });
                }
            }
            MADT_IOAPIC => {
                if entry_len >= 12 {
                    let id = unsafe { ((off + 2) as *const u8).read() };
                    let address = unsafe { ((off + 4) as *const u32).read_unaligned() };
                    let gsi_base = unsafe { ((off + 8) as *const u32).read_unaligned() };

                    io_apics.push(IoApicInfo {
                        id,
                        address,
                        gsi_base,
                    });
                    crate::serial_verbose_println!(
                        "  ACPI: I/O APIC #{} at {:#010x} GSI_base={}",
                        id,
                        address,
                        gsi_base
                    );
                }
            }
            MADT_ISO => {
                if entry_len >= 10 {
                    let bus = unsafe { ((off + 2) as *const u8).read() };
                    let source = unsafe { ((off + 3) as *const u8).read() };
                    let gsi = unsafe { ((off + 4) as *const u32).read_unaligned() };
                    let flags = unsafe { ((off + 8) as *const u16).read_unaligned() };

                    isos.push(IsoInfo {
                        bus,
                        source,
                        gsi,
                        flags,
                    });
                    crate::serial_verbose_println!(
                        "  ACPI: ISO IRQ{} -> GSI{} flags={:#x}",
                        source,
                        gsi,
                        flags
                    );
                }
            }
            MADT_LAPIC_NMI => {
                // NMI routing — acknowledge but don't need to act on it for basic SMP
            }
            _ => {}
        }

        off += entry_len;
    }

    Some(AcpiInfo {
        lapic_address,
        processors,
        io_apics,
        isos,
        mcfg_segments: Vec::new(),
        mcfg_trusted: false, // Populated by caller from MCFG table
        dmar: None,
        dmar_registers: None,
        ivrs: None,
        dma_tables_complete: false,
        vfct: None,
        tpm_supported: false,
    })
}
