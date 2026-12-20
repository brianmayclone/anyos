/// ACPI table parsing — finds LAPIC, I/O APIC, and processor information.
///
/// Searches for the RSDP signature, parses RSDT, and extracts the MADT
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

/// PCIe ECAM segment information (from MCFG table).
#[derive(Debug, Clone, Copy)]
pub struct McfgSegment {
    pub base_address: u64,
    pub segment_group: u16,
    pub start_bus: u8,
    pub end_bus: u8,
}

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
    pub(crate) ivrs: Option<super::amdvi::Result<super::amdvi::Scope>>,
    pub(crate) vfct: Vfct,
    pub(crate) tpm_crb: bool,
}

// RSDP signature: "RSD PTR "
const RSDP_SIGNATURE: [u8; 8] = *b"RSD PTR ";

#[repr(C, packed)]
struct Rsdp {
    signature: [u8; 8],
    checksum: u8,
    oem_id: [u8; 6],
    revision: u8,
    rsdt_address: u32,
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

/// Virtual address window for temporarily mapping ACPI tables.
const ACPI_MAP_BASE: u64 = 0xFFFF_FFFF_D020_0000;
#[path = "../../../../drivers/platform/tpm2.rs"]
pub(crate) mod tpm2;
static TPM2_METHOD: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

pub fn tpm2_method() -> u32 {
    TPM2_METHOD.load(core::sync::atomic::Ordering::Acquire)
}

/// Maximum ACPI table region we map (256 KiB = 64 pages)
const ACPI_MAP_PAGES: usize = 64;

/// Map a physical address range into the ACPI virtual window.
/// Returns the virtual address corresponding to `phys_addr`.
fn acpi_map(phys_addr: u32, size: u32) -> u64 {
    use crate::memory::address::{PhysAddr, VirtAddr};
    use crate::memory::virtual_mem;

    let phys_addr = phys_addr as u64;
    let size = size as u64;
    let page_start = phys_addr & !0xFFF;
    let page_end = (phys_addr + size + 0xFFF) & !0xFFF;
    let num_pages = ((page_end - page_start) / 0x1000) as usize;

    for i in 0..core::cmp::min(num_pages, ACPI_MAP_PAGES) {
        let virt = ACPI_MAP_BASE + (i as u64) * 0x1000;
        let phys = page_start + (i as u64) * 0x1000;
        virtual_mem::map_page(
            VirtAddr::new(virt),
            PhysAddr::new(phys),
            0x01, // PAGE_PRESENT (read-only is fine)
        );
    }

    // Return virtual address with proper offset within page
    ACPI_MAP_BASE + (phys_addr - page_start)
}

/// Unmap the ACPI virtual window.
fn acpi_unmap(num_pages: usize) {
    use crate::memory::address::VirtAddr;
    use crate::memory::virtual_mem;

    for i in 0..core::cmp::min(num_pages, ACPI_MAP_PAGES) {
        let virt = ACPI_MAP_BASE + (i as u64) * 0x1000;
        virtual_mem::unmap_page(VirtAddr::new(virt));
    }
}

/// Discover ACPI tables and parse MADT for SMP information.
///
/// If `rsdp_hint` is non-zero, it is used as the physical address of the RSDP
/// (provided by the UEFI bootloader). Otherwise the BIOS ROM area is scanned.
pub fn init(rsdp_hint: u32) -> Option<AcpiInfo> {
    let rsdp = find_rsdp(rsdp_hint)?;

    let rsdt_phys = unsafe { core::ptr::addr_of!((*rsdp).rsdt_address).read_unaligned() };
    crate::serial_verbose_println!("  ACPI: RSDP found, RSDT at {:#010x}", rsdt_phys);

    // Map the RSDT region (map 16 pages = 64 KiB to cover RSDT + nearby tables)
    let rsdt_virt = acpi_map(rsdt_phys, 0x10000);
    let rsdt = rsdt_virt as *const AcpiSdtHeader;

    // Verify RSDT signature
    let sig = unsafe { core::ptr::addr_of!((*rsdt).signature).read_unaligned() };
    if &sig != b"RSDT" {
        crate::serial_verbose_println!("  ACPI: RSDT signature mismatch");
        acpi_unmap(16);
        return None;
    }

    let rsdt_len = unsafe { core::ptr::addr_of!((*rsdt).length).read_unaligned() };
    let header_size = core::mem::size_of::<AcpiSdtHeader>() as u32;
    if !(header_size..=0x10000).contains(&rsdt_len) {
        acpi_unmap(ACPI_MAP_PAGES);
        return None;
    }
    let num_entries = (rsdt_len - header_size) / 4;

    crate::serial_verbose_println!("  ACPI: RSDT has {} table entries", num_entries);

    // Pre-read all RSDT entry addresses into a local array BEFORE any
    // remapping. acpi_map() reuses the same virtual window, so remapping
    // for a table at a different physical location destroys the RSDT mapping
    // and makes entries_base point to garbage on subsequent iterations.
    let entries_base = (rsdt_virt + header_size as u64) as *const u32;
    // A many-socket machine may list dozens of SSDTs before its MADT
    // or SRAT. The validated 64 KiB RSDT length bounds this allocation.
    let mut table_addrs = Vec::with_capacity(num_entries as usize);
    for i in 0..num_entries as usize {
        table_addrs.push(unsafe { entries_base.add(i).read_unaligned() });
    }

    // An unaligned RSDT can span 17 pages, even with a 64 KiB limit.
    acpi_unmap(ACPI_MAP_PAGES);

    let mut acpi_info: Option<AcpiInfo> = None;
    let mut mcfg_segments: Vec<McfgSegment> = Vec::new();
    let mut mcfg_trusted = None;
    let mut tpm_crb = None;
    let mut srat = Vec::new();
    let mut slit = Vec::new();
    let mut dmar = None;
    let mut ivrs = None;
    let mut vfct = None;

    for table_phys in table_addrs {
        if table_phys == 0 {
            continue;
        }

        let table_virt = acpi_map(table_phys, 0x1000);
        let table = table_virt as *const AcpiSdtHeader;
        let table_sig = unsafe { core::ptr::addr_of!((*table).signature).read_unaligned() };

        let table_len = unsafe { core::ptr::addr_of!((*table).length).read_unaligned() };
        let capacity = ACPI_MAP_PAGES * 4096 - (table_phys as usize & 4095);
        if !(header_size as usize..=capacity).contains(&(table_len as usize)) {
            if &table_sig == b"MCFG" {
                mcfg_trusted = Some(false);
            } else if &table_sig == b"DMAR" {
                dmar = Some(Err("invalid DMAR length"));
            } else if &table_sig == b"IVRS" {
                ivrs = Some(Err("invalid IVRS length"));
            } else if &table_sig == b"VFCT" {
                vfct = Some(Err("invalid VFCT length"));
            }
            acpi_unmap(ACPI_MAP_PAGES);
            continue;
        }

        if &table_sig == b"APIC" {
            crate::serial_verbose_println!(
                "  ACPI: MADT found at phys {:#010x} (len={})",
                table_phys,
                table_len
            );
            let madt_virt = acpi_map(table_phys, table_len);
            acpi_info = parse_madt(madt_virt, table_len);
        } else if &table_sig == b"TPM2" {
            let base = acpi_map(table_phys, table_len) as *const u8;
            let data = unsafe { core::slice::from_raw_parts(base, table_len as usize) };
            // Conflicting firmware descriptions must never trigger MMIO.
            tpm_crb = Some(tpm_crb.is_none() && tpm2::standard_crb(data));
            if let Some(method) = tpm2::start_method(data) {
                TPM2_METHOD.store(method, core::sync::atomic::Ordering::Release);
            }
        } else if &table_sig == b"SRAT" || &table_sig == b"SLIT" {
            // RSDT order is arbitrary. Copy the complete table before the
            // next ACPI mapping reuses the same virtual addresses.
            let base = acpi_map(table_phys, table_len) as *const u8;
            let target = if &table_sig == b"SRAT" { &mut srat } else { &mut slit };
            *target = unsafe { core::slice::from_raw_parts(base, table_len as usize) }.to_vec();
        } else if &table_sig == b"VFCT" {
            // The mapping is reused by the next SDT. Keep a bounded copy
            // until the PCI scan can match a VBIOS to an exact function.
            let mut copy = Vec::new();
            vfct = Some(if vfct.is_some() {
                Err("duplicate VFCT")
            } else if copy.try_reserve_exact(table_len as usize).is_err() {
                Err("VFCT allocation failed")
            } else {
                let base = acpi_map(table_phys, table_len) as *const u8;
                let bytes = unsafe { core::slice::from_raw_parts(base, table_len as usize) };
                copy.extend_from_slice(bytes);
                crate::serial_verbose_println!("  ACPI: VFCT found (len={})", table_len);
                Ok(copy)
            });
        } else if &table_sig == b"IVRS" {
            let base = acpi_map(table_phys, table_len) as *const u8;
            let bytes = unsafe { core::slice::from_raw_parts(base, table_len as usize) };
            ivrs = Some(if ivrs.is_some() {
                Err("duplicate IVRS")
            } else {
                super::amdvi::parse(bytes)
            });
        } else if &table_sig == b"DMAR" {
            let base = acpi_map(table_phys, table_len) as *const u8;
            let bytes = unsafe { core::slice::from_raw_parts(base, table_len as usize) };
            dmar = Some(if dmar.is_some() {
                Err("duplicate DMAR")
            } else {
                super::vtd::parse(bytes)
            });
        } else if &table_sig == b"MCFG" {
            crate::serial_verbose_println!(
                "  ACPI: MCFG found at phys {:#010x} (len={})",
                table_phys,
                table_len
            );
            let mcfg_virt = acpi_map(table_phys, table_len);
            let bytes = unsafe {
                core::slice::from_raw_parts(mcfg_virt as *const u8, table_len as usize)
            };
            mcfg_trusted = Some(mcfg_trusted.is_none()
                && bytes.len() == 60
                && bytes.iter().fold(0u8, |n, b| n.wrapping_add(*b)) == 0
                && bytes[36..44] == [0; 8]
                && bytes[56..60] == [0; 4]);
            if table_len >= 44 {
                mcfg_segments = parse_mcfg(mcfg_virt, table_len);
            }
        }

        acpi_unmap(ACPI_MAP_PAGES);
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
        if let Some(result) = &ivrs {
            crate::serial_println!("[amd-vi] IVRS {:?}", result.as_ref().map(|s| s.unit));
        }
        info.ivrs = ivrs;
        info.vfct = vfct;
        info.tpm_crb = tpm_crb.unwrap_or(false);
    }

    if acpi_info.is_none() {
        crate::serial_verbose_println!("  ACPI: MADT not found");
    }
    acpi_info
}

/// Search for the RSDP structure.
/// If `hint` is non-zero, use it directly (UEFI-provided address).
/// Otherwise searches EBDA and the 0xE0000-0xFFFFF BIOS ROM area.
fn find_rsdp(hint: u32) -> Option<*const Rsdp> {
    // If bootloader provided the RSDP address, use it directly.
    // The RSDP may be above the 128 MiB identity map (e.g. OVMF places it
    // at ~1 GiB), so we map it through the ACPI virtual window.
    if hint != 0 {
        let rsdp_virt = acpi_map(hint, core::mem::size_of::<Rsdp>() as u32);
        let rsdp = rsdp_virt as *const Rsdp;
        let sig = unsafe { core::ptr::addr_of!((*rsdp).signature).read_unaligned() };
        if sig == RSDP_SIGNATURE && validate_rsdp_checksum(rsdp) {
            crate::serial_verbose_println!(
                "  ACPI: Using RSDP from bootloader at phys {:#010x} (virt {:#018x})",
                hint,
                rsdp_virt
            );
            // Don't unmap — caller (init) will use rsdp pointer and remap as needed
            return Some(rsdp);
        }
        crate::serial_verbose_println!(
            "  ACPI: Bootloader RSDP hint {:#010x} invalid, falling back to scan",
            hint
        );
        acpi_unmap(1);
    }

    // Search the main BIOS area (0x000E0000 - 0x000FFFFF)
    let start = 0x000E0000usize;
    let end = 0x00100000usize;

    let mut addr = start;
    while addr < end {
        let ptr = addr as *const [u8; 8];
        let sig = unsafe { ptr.read() };
        if sig == RSDP_SIGNATURE {
            let rsdp = addr as *const Rsdp;
            if validate_rsdp_checksum(rsdp) {
                return Some(rsdp);
            }
        }
        addr += 16; // RSDP is always 16-byte aligned
    }

    // Search EBDA (Extended BIOS Data Area)
    // EBDA segment is stored at 0x040E (real-mode segment)
    let ebda_seg = unsafe { (0x040E as *const u16).read() };
    let ebda_start = (ebda_seg as usize) << 4;
    if ebda_start > 0 && ebda_start < 0xA0000 {
        let ebda_end = core::cmp::min(ebda_start + 1024, 0xA0000);
        let mut addr = ebda_start;
        while addr < ebda_end {
            let ptr = addr as *const [u8; 8];
            let sig = unsafe { ptr.read() };
            if sig == RSDP_SIGNATURE {
                let rsdp = addr as *const Rsdp;
                if validate_rsdp_checksum(rsdp) {
                    return Some(rsdp);
                }
            }
            addr += 16;
        }
    }

    None
}

fn validate_rsdp_checksum(rsdp: *const Rsdp) -> bool {
    let bytes = rsdp as *const u8;
    let mut sum: u8 = 0;
    for i in 0..20 {
        sum = sum.wrapping_add(unsafe { bytes.add(i).read() });
    }
    sum == 0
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
        ivrs: None,
        vfct: None,
        tpm_crb: false,
    })
}

/// Parse MCFG (Memory-mapped Configuration Space) ACPI table.
/// Returns a list of PCIe ECAM segments with base addresses and bus ranges.
fn parse_mcfg(mcfg_virt: u64, table_len: u32) -> Vec<McfgSegment> {
    let header_size = core::mem::size_of::<AcpiSdtHeader>() as u64;
    let mut segments = Vec::new();

    // MCFG has 8 bytes of reserved space after the SDT header, then
    // 16-byte entries: [base_address(8), segment_group(2), start_bus(1), end_bus(1), reserved(4)]
    let entries_start = header_size + 8; // Skip reserved
    let entry_size = 16u64;
    let data_len = table_len as u64 - entries_start;
    let num_entries = data_len / entry_size;

    for i in 0..num_entries {
        let entry_base = mcfg_virt + entries_start + i * entry_size;
        let base_address = unsafe { (entry_base as *const u64).read_unaligned() };
        let segment_group = unsafe { ((entry_base + 8) as *const u16).read_unaligned() };
        let start_bus = unsafe { *((entry_base + 10) as *const u8) };
        let end_bus = unsafe { *((entry_base + 11) as *const u8) };

        crate::serial_println!(
            "  PCIe ECAM segment {}: base={:#014x} buses {}-{}",
            segment_group,
            base_address,
            start_bus,
            end_bus
        );

        segments.push(McfgSegment {
            base_address,
            segment_group,
            start_bus,
            end_bus,
        });
    }

    segments
}
