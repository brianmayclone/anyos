//! ACPI Power Management support.
//!
//! Parses the Fixed ACPI Description Table (FADT / "FACP") from the XSDT or RSDT to
//! obtain PM1 event/control block addresses and SMI command port.
//!
//! Provides:
//! - C-state entry helpers (C1 via HLT, C2 via P_LVL2 port read).
//! - Sleep state request (SLP_TYP + SLP_EN written to PM1a_CNT).
//! - P-state frequency ratio read/write via IA32_PERF_CTL / IA32_PERF_STATUS
//!   (Intel) or MSR_AMD_PERF_CTL / MSR_AMD_PERF_STATUS (AMD).
//! - `shutdown()` for S5 power-off with QEMU/Bochs fallback.
//!
//! The ACPI tables are mapped using a private virtual window at
//! `0xFFFF_FFFF_D380_0000` (64 pages = 256 KiB), outside the dynamic MMIO allocator.

use crate::arch::x86::port::{inl, inw, outw};
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;

mod battery;
mod consumption;
static SUPPLIES: Spinlock<battery::Sources> = Spinlock::new(battery::Sources::new());

// ── Private Virtual Window ────────────────────────────────────────────────────

/// Virtual base address for ACPI PM table mapping (256 KiB = 64 pages).
/// Also used by the initial MADT discovery before any workers start.
const ACPI_PM_MAP_BASE: u64 = 0xFFFF_FFFF_D380_0000;
const ACPI_PM_MAP_PAGES: usize = 64;

pub(super) const SDT_HEADER_SIZE: usize = 36;
const MAX_SDT_SIZE: usize = 4 * 1024 * 1024;
const MAX_ROOT_TABLES: usize = 1024;
const MAX_AML_BYTES: usize = 16 * 1024 * 1024;

/// Copy firmware bytes during boot using the temporary read-only mapping.
pub(super) fn read_physical(mut phys: u64, mut out: &mut [u8]) -> Option<()> {
    use crate::memory::address::{PhysAddr, VirtAddr};
    use crate::memory::virtual_mem;
    use core::arch::x86_64::__cpuid;

    // CPUID is available in long mode. Check the extended leaf first.
    let bits = if unsafe { __cpuid(0x8000_0000) }.eax >= 0x8000_0008 {
        (unsafe { __cpuid(0x8000_0008) }.eax & 0xff).clamp(32, 52)
    } else {
        36
    };
    if phys == 0 || phys.checked_add(out.len() as u64)? > (1u64 << bits) {
        return None;
    }
    while !out.is_empty() {
        let offset = (phys & 4095) as usize;
        let count = out.len().min(ACPI_PM_MAP_PAGES * 4096 - offset);
        let pages = (offset + count).div_ceil(4096);
        let aligned = phys & !4095;
        let mut mapped = 0;
        while mapped < pages {
            let delta = mapped as u64 * 4096;
            if !virtual_mem::map_page(
                VirtAddr::new(ACPI_PM_MAP_BASE + delta),
                PhysAddr::new(aligned + delta),
                0x01,
            ) {
                break;
            }
            mapped += 1;
        }
        if mapped == pages {
            let source = unsafe {
                core::slice::from_raw_parts((ACPI_PM_MAP_BASE + offset as u64) as *const u8, count)
            };
            out[..count].copy_from_slice(source);
        }
        for page in 0..mapped {
            virtual_mem::unmap_page(VirtAddr::new(ACPI_PM_MAP_BASE + page as u64 * 4096));
        }
        if mapped != pages {
            return None;
        }
        phys += count as u64;
        out = &mut out[count..];
    }
    Some(())
}

fn checksum_valid(bytes: &[u8]) -> bool {
    bytes.iter().fold(0u8, |sum, &byte| sum.wrapping_add(byte)) == 0
}

pub(super) fn read_sdt_header(phys: u64) -> Option<[u8; SDT_HEADER_SIZE]> {
    let mut header = [0; SDT_HEADER_SIZE];
    read_physical(phys, &mut header)?;
    let length = u32::from_le_bytes(header[4..8].try_into().ok()?) as usize;
    (SDT_HEADER_SIZE..=MAX_SDT_SIZE).contains(&length).then_some(header)
}

pub(super) fn read_sdt(phys: u64, header: &[u8; SDT_HEADER_SIZE], limit: usize) -> Option<Vec<u8>> {
    let length = u32::from_le_bytes(header[4..8].try_into().ok()?) as usize;
    if length > limit {
        return None;
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(length).ok()?;
    bytes.resize(length, 0);
    read_physical(phys, &mut bytes)?;
    if !bytes.starts_with(header) || !checksum_valid(&bytes) {
        return None;
    }
    Some(bytes)
}

/// FADT fields extracted from the ACPI table.
/// Covers ACPI 1.0 + 2.0 fields needed for P-states, C-states, sleep, and reset.
#[derive(Debug, Clone, Copy)]
pub struct Fadt {
    /// IA-PC Boot Architecture bit 1. Old tables leave presence unknown.
    pub i8042_present: Option<bool>,
    /// ACPI Preferred_PM_Profile, zero if unspecified or reserved.
    pub preferred_pm_profile: u8,
    /// Legacy 32-bit DSDT physical address.
    pub dsdt: u32,
    /// SCI interrupt vector (x86 IRQ line).
    pub sci_interrupt: u16,
    /// SMI command port (write `acpi_enable` here to take ACPI ownership).
    pub smi_cmd: u32,
    /// Value to write to `smi_cmd` to enable ACPI mode.
    pub acpi_enable: u8,
    /// Value to write to `smi_cmd` to disable ACPI mode.
    pub acpi_disable: u8,
    /// PM1a Event Block port address.
    pub pm1a_evt_blk: u32,
    /// PM1b Event Block port address (0 if not present).
    pub pm1b_evt_blk: u32,
    /// PM1a Control Block port address.
    pub pm1a_cnt_blk: u32,
    /// PM1b Control Block port address (0 if not present).
    pub pm1b_cnt_blk: u32,
    /// PM2 Control Block port address (0 if not present).
    pub pm2_cnt_blk: u32,
    /// Power Management Timer port address.
    pub pm_tmr_blk: u32,
    /// GPE0 Block port address.
    pub gpe0_blk: u32,
    /// GPE1 Block port address.
    pub gpe1_blk: u32,
    /// PM1 event block register length in bytes.
    pub pm1_evt_len: u8,
    /// PM1 control block register length in bytes.
    pub pm1_cnt_len: u8,
    /// PM timer register length in bytes.
    pub pm_tmr_len: u8,
    /// Worst-case C2 latency in microseconds.
    pub p_lvl2_lat: u16,
    /// Worst-case C3 latency in microseconds.
    pub p_lvl3_lat: u16,
    /// Duty cycle offset (throttling control).
    pub duty_offset: u8,
    /// Duty cycle width bits.
    pub duty_width: u8,
    /// IA-PC Boot Architecture flags.
    pub iapc_boot_arch: u16,
    /// FADT feature flags.
    pub flags: u32,
    /// FADT table length (from SDT header). Used to check ACPI 2.0+ availability.
    pub table_length: u32,
    /// ACPI 2.0+ RESET_REG: address space ID (0 = system memory, 1 = system I/O).
    pub reset_reg_addr_space: u8,
    /// ACPI 2.0+ RESET_REG: register address (port or MMIO address).
    pub reset_reg_address: u64,
    /// ACPI 2.0+ RESET_VALUE: value to write to trigger platform reset.
    pub reset_value: u8,
    /// ACPI 2.0+ X_DSDT physical address (0 if unavailable).
    pub x_dsdt: u64,
}

// ── Global State ─────────────────────────────────────────────────────────────

/// Cached FADT, populated by init().
static FADT: Spinlock<Option<Fadt>> = Spinlock::new(None);
static RSDP_PHYS: Spinlock<Option<u64>> = Spinlock::new(None);
static S5_TYPES: Spinlock<Option<(u16, u16)>> = Spinlock::new(None);

/// Return the firmware RSDP for deferred AML initialization. Published only
/// after the root table, FADT, DSDT and every SSDT/PSDT passed bounded validation.
pub fn rsdp_phys() -> Option<u64> {
    *RSDP_PHYS.lock()
}

/// A checked copy of the n-th table with this signature.
pub fn table(signature: &[u8; 4], n: usize) -> Option<Vec<u8>> {
    if signature == b"DSDT" {
        // Only the FADT knows where it is.
        let fadt = *FADT.lock();
        return dsdt(&fadt?).filter(|_| n == 0);
    }
    let hint = u32::try_from(rsdp_phys()?).ok()?;
    let (_, addresses) = root_entries(hint)?;
    addresses
        .iter()
        .filter_map(|&phys| Some((phys, read_sdt_header(phys)?)))
        .filter(|(_, header)| header.starts_with(signature))
        .nth(n)
        .and_then(|(phys, header)| read_sdt(phys, &header, MAX_SDT_SIZE))
}

fn dsdt(fadt: &Fadt) -> Option<Vec<u8>> {
    let phys = if fadt.x_dsdt != 0 { fadt.x_dsdt } else { u64::from(fadt.dsdt) };
    let header = read_sdt_header(phys)?;
    header.starts_with(b"DSDT").then(|| read_sdt(phys, &header, MAX_SDT_SIZE))?
}

/// Read the ACPI root table and discover firmware resources during boot.
/// rsdp_hint is the bootloader's physical RSDP address, or zero for BIOS scan.
pub fn init(rsdp_hint: u32) {
    *FADT.lock() = None;
    *RSDP_PHYS.lock() = None;
    *S5_TYPES.lock() = None;

    let Some((rsdp, addresses)) = root_entries(rsdp_hint) else {
        crate::serial_verbose_println!("  ACPI PM: valid root table not found");
        return;
    };

    let mut fadt = None;
    let mut complete = true;
    let mut remaining = MAX_AML_BYTES;
    let mut gz13 = false;
    let mut bgnv = false;
    for (index, &phys) in addresses.iter().enumerate() {
        if addresses[..index].contains(&phys) {
            continue;
        }
        let Some(header) = read_sdt_header(phys) else {
            complete = false;
            continue;
        };
        match &header[..4] {
            b"FACP" => {
                let candidate = read_sdt(phys, &header, 4096)
                    .and_then(|bytes| parse_fadt_table(&bytes));
                if candidate.is_none() || fadt.is_some() {
                    complete = false;
                }
                if fadt.is_none() {
                    fadt = candidate;
                }
            }
            b"SSDT" | b"PSDT" => {
                let Some(bytes) = read_sdt(phys, &header, remaining) else {
                    complete = false;
                    continue;
                };
                remaining -= bytes.len();
                let (store, placeholder) = super::pad_host::lenovo_fields(&bytes);
                gz13 |= store;
                bgnv |= placeholder;
                inspect_aml_table(&bytes);
            }
            _ => {}
        }
    }

    *FADT.lock() = fadt;
    let Some(fadt) = fadt else {
        crate::serial_verbose_println!("  ACPI PM: FADT not found or parse failed");
        return;
    };
    crate::serial_verbose_println!(
        "[OK] ACPI PM: FADT parsed — PM1a_CNT={:#010x} PM_TMR={:#010x} SCI_INT={}",
        fadt.pm1a_cnt_blk,
        fadt.pm_tmr_blk,
        fadt.sci_interrupt
    );
    let Some(dsdt) = dsdt(&fadt) else { return };
    inspect_aml_table(&dsdt);
    *S5_TYPES.lock() = parse_s5_sleep_types(&dsdt);

    if complete && dsdt.len() <= remaining {
        super::pad_host::configure_ec_store(&dsdt, gz13, bgnv);
        *RSDP_PHYS.lock() = Some(rsdp);
    } else {
        crate::serial_verbose_println!("  ACPI PM: AML namespace validation failed");
    }
}

/// Get a copy of the cached FADT.
pub fn get_fadt() -> Option<Fadt> {
    *FADT.lock()
}

/// Return validated firmware root entries in table order, including duplicate
/// address references for callers that must reject ambiguous platform tables.
pub(super) fn root_entries(hint: u32) -> Option<(u64, Vec<u64>)> {
    let (rsdp, root_phys, entry_size) = find_root_table(hint)?;
    let header = read_sdt_header(root_phys)?;
    let signature = if entry_size == 8 { b"XSDT" } else { b"RSDT" };
    if &header[..4] != signature {
        return None;
    }
    let root = read_sdt(root_phys, &header, SDT_HEADER_SIZE + MAX_ROOT_TABLES * entry_size)?;
    let entries = &root[SDT_HEADER_SIZE..];
    if entries.len() % entry_size != 0 {
        return None;
    }
    crate::serial_verbose_println!(
        "  ACPI: RSDP found, {} at {:#x}",
        if entry_size == 8 { "XSDT" } else { "RSDT" },
        root_phys
    );

    let mut addresses = Vec::new();
    addresses.try_reserve_exact(entries.len() / entry_size).ok()?;
    for entry in entries.chunks_exact(entry_size) {
        let phys = if entry_size == 8 {
            u64::from_le_bytes(entry.try_into().ok()?)
        } else {
            u32::from_le_bytes(entry.try_into().ok()?) as u64
        };
        addresses.push(phys);
    }
    Some((rsdp, addresses))
}

/// Prefer the extended ACPI root when the RSDP advertises one.
fn root_at(phys: u64) -> Option<(u64, u64, usize)> {
    let mut legacy = [0; 20];
    read_physical(phys, &mut legacy)?;
    if &legacy[..8] != b"RSD PTR " || !checksum_valid(&legacy) {
        return None;
    }
    let rsdt = u32::from_le_bytes(legacy[16..20].try_into().ok()?) as u64;
    if legacy[15] >= 2 {
        let mut extended = [0; 36];
        read_physical(phys, &mut extended)?;
        if !extended.starts_with(&legacy) {
            return None;
        }
        let length = u32::from_le_bytes(extended[20..24].try_into().ok()?) as usize;
        if !(36..=4096).contains(&length) {
            return None;
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(length).ok()?;
        bytes.resize(length, 0);
        read_physical(phys, &mut bytes)?;
        if !bytes.starts_with(&extended) || !checksum_valid(&bytes) {
            return None;
        }
        let xsdt = u64::from_le_bytes(extended[24..32].try_into().ok()?);
        if xsdt != 0 {
            return Some((phys, xsdt, 8));
        }
    }
    (rsdt != 0).then_some((phys, rsdt, 4))
}

fn find_root_table(hint: u32) -> Option<(u64, u64, usize)> {
    if hint != 0 {
        if let Some(root) = root_at(u64::from(hint)) {
            return Some(root);
        }
        crate::serial_verbose_println!("  ACPI PM: bootloader RSDP hint invalid, scanning");
    }

    // Search the first KiB of EBDA, then the legacy BIOS ROM range.
    // Both are identity-mapped during boot.
    // The lowest page itself is not, once driver development guards it.
    let segment = crate::memory::physmap::phys_to_virt_or_identity(crate::memory::address::PhysAddr::new(0x040e));
    let ebda = unsafe { (segment as *const u16).read_unaligned() } as usize * 16;
    let ebda_start = if ebda > 0 && ebda < 0xa0000 { ebda } else { 0 };
    let ebda_end = if ebda_start != 0 {
        core::cmp::min(ebda_start + 1024, 0xa0000)
    } else {
        0
    };
    for range in [ebda_start..ebda_end, 0x000e_0000..0x0010_0000] {
        for addr in range.step_by(16) {
            if unsafe { (addr as *const [u8; 8]).read() } == *b"RSD PTR " {
                if let Some(root) = root_at(addr as u64) {
                    return Some(root);
                }
            }
        }
    }
    None
}

/// Parse the validated FADT and extract the relevant fields.
fn parse_fadt_table(bytes: &[u8]) -> Option<Fadt> {
    // FADT layout (ACPI spec, all offsets from start of table header):
    //   [0..36]   AcpiSdtHeader
    //   [36..40]  FIRMWARE_CTRL (physical address of FACS)
    //   [40..44]  DSDT physical address
    //   [44]      Reserved (ACPI 1.0: INT_MODEL)
    //   [45]      PREFERRED_PM_PROFILE
    //   [46..48]  SCI_INT
    //   [48..52]  SMI_CMD
    //   [52]      ACPI_ENABLE
    //   [53]      ACPI_DISABLE
    //   [54]      S4BIOS_REQ
    //   [55]      PSTATE_CNT
    //   [56..60]  PM1a_EVT_BLK
    //   [60..64]  PM1b_EVT_BLK
    //   [64..68]  PM1a_CNT_BLK
    //   [68..72]  PM1b_CNT_BLK
    //   [72..76]  PM2_CNT_BLK
    //   [76..80]  PM_TMR_BLK
    //   [80..84]  GPE0_BLK
    //   [84..88]  GPE1_BLK
    //   [88]      PM1_EVT_LEN
    //   [89]      PM1_CNT_LEN
    //   [90]      PM2_CNT_LEN
    //   [91]      PM_TMR_LEN
    //   [92]      GPE0_BLK_LEN
    //   [93]      GPE1_BLK_LEN
    //   [94]      GPE1_BASE
    //   [95]      CST_CNT
    //   [96..98]  P_LVL2_LAT
    //   [98..100] P_LVL3_LAT
    //   [100..102]FLUSH_SIZE
    //   [102..104]FLUSH_STRIDE
    //   [104]     DUTY_OFFSET
    //   [105]     DUTY_WIDTH
    //   [106]     DAY_ALRM
    //   [107]     MON_ALRM
    //   [108]     CENTURY
    //   [109..111]IAPC_BOOT_ARCH
    //   [111]     Reserved
    //   [112..116]FLAGS

    if bytes.len() < 116 {
        return None;
    }
    let b = bytes.as_ptr();

    // Helper: read a u32 at byte offset from table start
    macro_rules! ru32 {
        ($off:expr) => {
            unsafe { (b.add($off) as *const u32).read_unaligned() }
        };
    }
    macro_rules! ru16 {
        ($off:expr) => {
            unsafe { (b.add($off) as *const u16).read_unaligned() }
        };
    }
    macro_rules! ru8 {
        ($off:expr) => {
            unsafe { b.add($off).read() }
        };
    }

    // Read table length from the SDT header (offset 4) for ACPI 2.0+ field bounds check.
    let table_length = ru32!(4);

    let dsdt = ru32!(40);
    let sci_interrupt = ru16!(46);
    let smi_cmd = ru32!(48);
    let acpi_enable = ru8!(52);
    let acpi_disable = ru8!(53);
    let pm1a_evt_blk = ru32!(56);
    let pm1b_evt_blk = ru32!(60);
    let pm1a_cnt_blk = ru32!(64);
    let pm1b_cnt_blk = ru32!(68);
    let pm2_cnt_blk = ru32!(72);
    let pm_tmr_blk = ru32!(76);
    let gpe0_blk = ru32!(80);
    let gpe1_blk = ru32!(84);
    let pm1_evt_len = ru8!(88);
    let pm1_cnt_len = ru8!(89);
    let pm_tmr_len = ru8!(91);
    let p_lvl2_lat = ru16!(96);
    let p_lvl3_lat = ru16!(98);
    let duty_offset = ru8!(104);
    let duty_width = ru8!(105);
    let iapc_boot_arch = ru16!(109);
    let flags = ru32!(112);

    // ACPI 2.0+ layout:
    //   [116..128) RESET_REG GAS
    //   [128]      RESET_VALUE
    //   [140..148) X_DSDT
    let (reset_reg_addr_space, reset_reg_address, reset_value, x_dsdt) = if table_length >= 148 {
        macro_rules! ru64 {
            ($off:expr) => {
                unsafe { (b.add($off) as *const u64).read_unaligned() }
            };
        }
        let addr_space = ru8!(116);
        let address = ru64!(120);
        let value = ru8!(128);
        let x_dsdt = ru64!(140);
        crate::serial_verbose_println!(
            "  ACPI PM: RESET_REG addr_space={} address={:#010x} value={:#04x}",
            addr_space,
            address,
            value
        );
        (addr_space, address, value, x_dsdt)
    } else {
        (0, 0u64, 0u8, 0u64)
    };

    Some(Fadt {
        i8042_present: if table_length >= 111 && ru8!(8) >= 3 {
            Some(ru16!(109) & 2 != 0)
        } else {
            None
        },
        preferred_pm_profile: if table_length > 45 && ru8!(8) >= 3 { ru8!(45) } else { 0 },
        dsdt,
        sci_interrupt,
        smi_cmd,
        acpi_enable,
        acpi_disable,
        pm1a_evt_blk,
        pm1b_evt_blk,
        pm1a_cnt_blk,
        pm1b_cnt_blk,
        pm2_cnt_blk,
        pm_tmr_blk,
        gpe0_blk,
        gpe1_blk,
        pm1_evt_len,
        pm1_cnt_len,
        pm_tmr_len,
        p_lvl2_lat,
        p_lvl3_lat,
        duty_offset,
        duty_width,
        iapc_boot_arch,
        flags,
        table_length,
        reset_reg_addr_space,
        reset_reg_address,
        reset_value,
        x_dsdt,
    })
}

// ── C-State Helpers ───────────────────────────────────────────────────────────

/// Enter CPU C1 idle state by executing HLT.
/// The CPU resumes on any enabled interrupt.
#[inline]
pub fn enter_c1() {
    // Safety: HLT is safe here; the kernel enables interrupts before calling
    // the scheduler idle path that uses this function.
    unsafe {
        core::arch::asm!("hlt", options(nostack, preserves_flags));
    }
}

/// Enter CPU C2 idle state by reading the P_LVL2 port from the FADT.
/// The hardware transitions to C2 upon the read; the CPU resumes on an
/// interrupt or SMI.
pub fn enter_c2(fadt: &Fadt) {
    if fadt.p_lvl2_lat > 100 {
        // Latency too high; fall back to C1 to avoid hurting responsiveness.
        enter_c1();
        return;
    }
    let lvl2_port = (fadt.pm_tmr_blk + 8) as u16;
    // Safety: reading from a PM I/O port causes a C2 state entry on ICH hardware.
    // Safety: reading the P_LVL2 I/O port triggers a C2 state entry.
    let _dummy = unsafe { inl(lvl2_port) };
    let _ = _dummy;
}

pub fn request_sleep_state(state: SleepState) {
    let fadt = match get_fadt() {
        Some(f) => f,
        None => {
            crate::serial_verbose_println!("  ACPI PM: request_sleep_state — no FADT");
            return;
        }
    };

    if state == SleepState::S0 {
        return;
    }

    enable_acpi_mode(&fadt);

    let (slp_typ_a, slp_typ_b) = match sleep_types_for_state(state) {
        Some(v) => v,
        None => return,
    };

    crate::serial_verbose_println!(
        "  ACPI PM: requesting sleep state {:?} — SLP_TYPa={} SLP_TYPb={}",
        state,
        slp_typ_a,
        slp_typ_b
    );

    let port_a = fadt.pm1a_cnt_blk as u16;
    let current_a = unsafe { inw(port_a) };
    let value_a = (current_a & !((0x7 << 10) | (1 << 13))) | (slp_typ_a << 10);
    unsafe {
        outw(port_a, value_a);
        outw(port_a, value_a | (1 << 13));
    }

    // Optional: write to PM1b_CNT if it exists
    if fadt.pm1b_cnt_blk != 0 {
        let port_b = fadt.pm1b_cnt_blk as u16;
        let current_b = unsafe { inw(port_b) };
        let value_b = (current_b & !((0x7 << 10) | (1 << 13))) | (slp_typ_b << 10);
        unsafe {
            outw(port_b, value_b);
            outw(port_b, value_b | (1 << 13));
        }
    }
}

/// Desired sleep / power state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepState {
    /// S0 — Normal running (no action).
    S0,
    /// S5 — Soft power off.
    S5,
}

fn parse_pkg_length(bytes: &[u8], offset: usize) -> Option<(usize, usize)> {
    let lead = *bytes.get(offset)?;
    let follow_count = (lead >> 6) as usize;
    if follow_count > 3 || offset + follow_count >= bytes.len() {
        return None;
    }

    let mut value = (lead & 0x0F) as usize;
    for i in 0..follow_count {
        let b = *bytes.get(offset + 1 + i)? as usize;
        value |= b << (4 + i * 8);
    }
    Some((value, 1 + follow_count))
}

fn parse_aml_integer(bytes: &[u8], offset: usize) -> Option<(u16, usize)> {
    let op = *bytes.get(offset)?;
    match op {
        0x00 => Some((0, 1)),
        0x01 => Some((1, 1)),
        0x0A => Some((*bytes.get(offset + 1)? as u16, 2)),
        0x0B => {
            let lo = *bytes.get(offset + 1)? as u16;
            let hi = *bytes.get(offset + 2)? as u16;
            Some((lo | (hi << 8), 3))
        }
        0x0C => {
            let b0 = *bytes.get(offset + 1)? as u32;
            let b1 = *bytes.get(offset + 2)? as u32;
            let b2 = *bytes.get(offset + 3)? as u32;
            let b3 = *bytes.get(offset + 4)? as u32;
            Some((
                ((b0 | (b1 << 8) | (b2 << 16) | (b3 << 24)) & 0xFFFF) as u16,
                5,
            ))
        }
        0x0E => {
            let mut value = 0u64;
            for i in 0..8 {
                value |= (*bytes.get(offset + 1 + i)? as u64) << (i * 8);
            }
            Some(((value & 0xFFFF) as u16, 9))
        }
        _ if op <= 0x3F => Some((op as u16, 1)),
        _ => None,
    }
}

fn parse_s5_sleep_types(table: &[u8]) -> Option<(u16, u16)> {
    let body = table.get(SDT_HEADER_SIZE..)?;

    let mut result = None;
    for i in 0..body.len().saturating_sub(4) {
        if &body[i..i + 4] != b"_S5_" {
            continue;
        }

        let has_nameop = (i >= 1 && body[i - 1] == 0x08)
            || (i >= 2 && body[i - 2] == 0x08 && body[i - 1] == b'\\');
        if !has_nameop {
            continue;
        }

        let mut off = i + 4;
        if body.get(off) != Some(&0x12) {
            continue;
        }
        off += 1;

        let (_pkg_len, pkg_len_bytes) = match parse_pkg_length(body, off) {
            Some(v) => v,
            None => continue,
        };
        off += pkg_len_bytes;

        if body.get(off).is_none() {
            continue;
        }
        off += 1;

        let (slp_typ_a, used_a) = match parse_aml_integer(body, off) {
            Some(v) => v,
            None => continue,
        };
        off += used_a;
        let (slp_typ_b, _used_b) = match parse_aml_integer(body, off) {
            Some(v) => v,
            None => continue,
        };

        result = Some((slp_typ_a & 0x7, slp_typ_b & 0x7));
        break;
    }

    result
}

fn sleep_types_for_state(state: SleepState) -> Option<(u16, u16)> {
    match state {
        SleepState::S0 => None,
        // Another value would mean a different kind of sleep.
        SleepState::S5 => *S5_TYPES.lock(),
    }
}

fn enable_acpi_mode(fadt: &Fadt) {
    if fadt.pm1a_cnt_blk == 0 {
        return;
    }

    let port = fadt.pm1a_cnt_blk as u16;
    if unsafe { inw(port) } & 1 != 0 {
        return;
    }

    if fadt.smi_cmd == 0 || fadt.acpi_enable == 0 {
        return;
    }

    crate::serial_verbose_println!(
        "  ACPI PM: enabling ACPI mode via SMI_CMD {:#010x} value {:#04x}",
        fadt.smi_cmd,
        fadt.acpi_enable
    );
    unsafe {
        crate::arch::x86::port::outb(fadt.smi_cmd as u16, fadt.acpi_enable);
    }

    for _ in 0..1_000_000u32 {
        if unsafe { inw(port) } & 1 != 0 {
            crate::serial_verbose_println!("  ACPI PM: ACPI mode enabled");
            return;
        }
        core::hint::spin_loop();
    }

    crate::serial_verbose_println!("  ACPI PM: ACPI mode did not report SCI_EN");
}

// ── P-State (Frequency Scaling) ───────────────────────────────────────────────

// Intel SpeedStep MSRs
const IA32_PERF_CTL: u32 = 0x199;
const IA32_PERF_STATUS: u32 = 0x198;

// AMD PowerNow MSRs
const MSR_AMD_PERF_CTL: u32 = 0xC001_0062;
const MSR_AMD_PERF_STATUS: u32 = 0xC001_0063;

/// Set the CPU frequency ratio.
///
/// - Intel: writes `ratio` to bits [15:8] of `IA32_PERF_CTL`.
/// - AMD:   writes `ratio & 0x07` to bits [2:0] of `MSR_AMD_PERF_CTL`
///           (P-state index 0–7).
pub fn set_perf_level(ratio: u8) {
    use crate::drivers::thermal::cpu_vendor;
    use crate::drivers::thermal::CpuVendor;

    match cpu_vendor() {
        CpuVendor::Intel => {
            let val = (ratio as u64) << 8;
            // Safety: writing IA32_PERF_CTL adjusts CPU frequency; valid on Intel CPUs
            // with SpeedStep (CPUID 6 EAX bit 5). The power driver already checked this.
            unsafe {
                wrmsr(IA32_PERF_CTL, val);
            }
        }
        CpuVendor::Amd => {
            let pstate_idx = (ratio & 0x07) as u64;
            unsafe {
                wrmsr(MSR_AMD_PERF_CTL, pstate_idx);
            }
        }
        CpuVendor::Unknown => {
            crate::serial_verbose_println!("  ACPI PM: set_perf_level — unknown CPU vendor");
        }
    }
}

/// Read the current CPU frequency ratio.
///
/// - Intel: reads bits [15:8] of `IA32_PERF_STATUS`.
/// - AMD:   reads bits [2:0] of `MSR_AMD_PERF_STATUS` (current P-state index).
///
/// Returns the raw ratio/index byte.
pub fn get_perf_level() -> u8 {
    use crate::drivers::thermal::cpu_vendor;
    use crate::drivers::thermal::CpuVendor;

    match cpu_vendor() {
        CpuVendor::Intel => {
            let val = unsafe { rdmsr(IA32_PERF_STATUS) };
            ((val >> 8) & 0xFF) as u8
        }
        CpuVendor::Amd => {
            let val = unsafe { rdmsr(MSR_AMD_PERF_STATUS) };
            (val & 0x07) as u8
        }
        CpuVendor::Unknown => 0,
    }
}

/// Approximate CPU frequency from a ratio value (Intel-style: ratio × 100 MHz).
///
/// For AMD this is less meaningful (the ratio is a P-state index, not a
/// multiplier), but we return `ratio * 100` as a consistent approximation.
pub fn get_perf_ratio_mhz(ratio: u8) -> u32 {
    (ratio as u32) * 100
}

// ── Shutdown / Power-Off ──────────────────────────────────────────────────────

/// ACPI power-off: write S5 sleep state to PM1a_CNT, with emulator fallbacks.
///
/// Fallback sequence if FADT is unavailable:
/// 1. QEMU "isa-debug-exit" or ACPI shutdown port 0x604.
/// 2. Bochs ACPI shutdown port 0xB004.
/// 3. Spin-loop halt.
pub fn shutdown() {
    crate::serial_verbose_println!("  ACPI PM: shutdown() initiated");

    if get_fadt().is_some() {
        if let Some(fadt) = get_fadt() {
            enable_acpi_mode(&fadt);
        }
        sleep::off();
        // Without the interpreter: only the sleep type of the firmware
        request_sleep_state(SleepState::S5);

        // Allow a brief moment for the hardware to process the write before falling through
        for _ in 0..100_000 {
            core::hint::spin_loop();
        }
        crate::serial_verbose_println!(
            "  ACPI PM: S5 write did not take effect, trying fallback ports"
        );
    }

    // These ports belong to virtual machines. A computer may use them for
    // something else.
    if core::arch::x86_64::__cpuid(1).ecx >> 31 == 0 {
        crate::serial_println!("kernel: the computer did not switch off");
        loop {
            crate::arch::hal::halt();
        }
    }
    // Fallback: QEMU ACPI shutdown port (also works on many virtio/KVM setups)
    crate::serial_verbose_println!("  ACPI PM: trying port 0x604 (QEMU)");
    unsafe {
        outw(0x604, 0x2000);
    }

    crate::serial_verbose_println!("  ACPI PM: trying port 0x4004 (VirtualBox)");
    unsafe {
        outw(0x4004, 0x3400);
    }

    // Fallback: Bochs ACPI shutdown
    crate::serial_verbose_println!("  ACPI PM: trying port 0xB004 (Bochs)");
    unsafe {
        outw(0xB004, 0x2000);
    }

    // Nothing worked; halt indefinitely
    crate::serial_verbose_println!("  ACPI PM: shutdown fallback exhausted, halting");
    loop {
        crate::arch::hal::halt();
    }
}

/// Power off via ACPI given an explicit FADT reference (used by callers that
/// already have a validated FADT without re-locking FADT global).
pub fn acpi_poweroff(fadt: &Fadt) {
    let _ = fadt;
    request_sleep_state(SleepState::S5);
}

/// Attempt a platform reboot via the ACPI RESET_REG (FADT offset 128+).
///
/// Returns `true` if ACPI reset register was found and written (caller should
/// spin briefly and fall through if it didn't take effect).
/// Returns `false` if no usable ACPI reset register is available.
pub fn acpi_reboot() -> bool {
    let fadt = match get_fadt() {
        Some(f) => f,
        None => return false,
    };
    // ACPI 2.0+ RESET_REG must have a non-zero address
    if fadt.reset_reg_address == 0 || fadt.reset_value == 0 {
        return false;
    }
    match fadt.reset_reg_addr_space {
        1 => {
            // System I/O space
            let port = fadt.reset_reg_address as u16;
            crate::serial_println!(
                "kernel: ACPI reboot via I/O port {:#06x} value {:#04x}",
                port,
                fadt.reset_value
            );
            unsafe {
                crate::arch::x86::port::outb(port, fadt.reset_value);
            }
            true
        }
        0 => {
            // System Memory space
            let addr = fadt.reset_reg_address;
            crate::serial_println!(
                "kernel: ACPI reboot via MMIO {:#010x} value {:#04x}",
                addr,
                fadt.reset_value
            );
            unsafe {
                (addr as *mut u8).write_volatile(fadt.reset_value);
            }
            true
        }
        _ => false,
    }
}

// ── MSR Helpers ───────────────────────────────────────────────────────────────

/// Read a Model Specific Register.
///
/// # Safety
/// RDMSR with an unsupported MSR causes a #GP fault. Callers must guard with
/// CPUID capability checks before invoking.
#[inline]
unsafe fn rdmsr(msr: u32) -> u64 {
    let lo: u32;
    let hi: u32;
    core::arch::asm!(
        "rdmsr",
        in("ecx") msr,
        out("eax") lo,
        out("edx") hi,
        options(nostack, preserves_flags),
    );
    ((hi as u64) << 32) | (lo as u64)
}

/// Write a Model Specific Register.
///
/// # Safety
/// WRMSR with an unsupported MSR causes a #GP fault. Writing incorrect values
/// can affect CPU frequency, voltage, and power state.
#[inline]
unsafe fn wrmsr(msr: u32, value: u64) {
    let lo = value as u32;
    let hi = (value >> 32) as u32;
    core::arch::asm!(
        "wrmsr",
        in("ecx") msr,
        in("eax") lo,
        in("edx") hi,
        options(nostack, preserves_flags),
    );
}

/// Supply validated tables to the existing static power-source decoder.
pub fn has_at_keyboard() -> bool {
    SUPPLIES.lock().at_keyboard
}

pub fn keyboard_port_only() -> bool {
    SUPPLIES.lock().keyboard_port_only()
}

use core::sync::atomic::{AtomicBool, Ordering};
static POWER_HINT: AtomicBool = AtomicBool::new(false);
static POWER: Spinlock<Option<(u64, [u32; 5])>> = Spinlock::new(None);

pub(crate) fn has_power_methods() -> bool {
    POWER_HINT.load(Ordering::Acquire)
}

fn inspect_aml_table(data: &[u8]) {
    // A name is a scheduling hint only. The worker must still find a real
    // device and validate its resources in the checksum-checked namespace.
    if data.windows(4).any(|s| matches!(s, b"_BST" | b"_PSR")) {
        POWER_HINT.store(true, Ordering::Release);
    }
    SUPPLIES.lock().discover(data);
}

#[path = "../../../../drivers/platform/acpi_ec.rs"]
mod acpi_ec;
pub(crate) mod events;
pub(crate) mod backlight;
mod deep;
pub(crate) mod sleep;

/// Only controllers declaring an unshared legacy port pair reach this path,
/// and only the power worker owns it. It may sleep between two samples.
struct EcPorts;
impl acpi_ec::Ports for EcPorts {
    fn status(&mut self) -> u8 {
        unsafe { crate::arch::x86::port::inb(0x66) }
    }
    fn command(&mut self, value: u8) {
        unsafe { crate::arch::x86::port::outb(0x66, value) }
    }
    fn data(&mut self) -> u8 {
        unsafe { crate::arch::x86::port::inb(0x62) }
    }
    fn write(&mut self, value: u8) {
        unsafe { crate::arch::x86::port::outb(0x62, value) }
    }
    fn now_us(&self) -> u64 {
        super::pit::elapsed_100ns() / 10
    }
    fn relax(&mut self, waited_us: u64) {
        if waited_us < 100 {
            core::hint::spin_loop();
        } else {
            crate::task::scheduler::sleep_until(super::pit::get_ticks().wrapping_add(1));
        }
    }
}
fn read_ec(offset: u8) -> Option<u8> {
    acpi_ec::read(&mut EcPorts, offset)
}

/// Static Type-C port records. No firmware access while sampling.
pub fn usb_c_ports(out: &mut [u8]) -> usize {
    SUPPLIES.lock().connectors.inventory(out)
}

/// Keep fan enumeration passive. Only constant status and speed values
/// can be reported without triggering controller traffic from sysinfo.
pub fn fans(out: &mut [u32; 16]) -> usize {
    SUPPLIES.lock().fans(out, |_| None)
}

extern "C" {
    fn anyos_power_init(
        read: extern "C" fn(u8) -> u32,
        write: extern "C" fn(u8, u8) -> u32,
    ) -> u32;
    fn anyos_power_stalled() -> u32;
    fn anyos_power_read(packs: *mut [u32; 5], online: *mut u32) -> u32;
    /// Rate, voltage and capacity when new, as of the last reading
    fn anyos_power_details(battery: u32, out: *mut [u32; 3]);
}

extern "C" fn read_ec_byte(offset: u8) -> u32 {
    read_ec(offset).map(u32::from).unwrap_or(u32::MAX)
}

/// WR_EC on behalf of a firmware method, such as the page select register
/// that battery methods set before reading. The kernel itself never writes.
extern "C" fn write_ec_byte(offset: u8, value: u8) -> u32 {
    u32::from(acpi_ec::write(&mut EcPorts, offset, value).is_some())
}

/// Does the firmware report the battery through its methods?
static DYNAMIC: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

static METER: crate::sync::spinlock::Spinlock<consumption::Meter> =
    crate::sync::spinlock::Spinlock::new(consumption::Meter::new());

/// One line per battery at the start, and each minute without mains power
fn log_consumption(packs: &[[u32; 5]], online: u32) {
    use consumption::Known;
    let now = super::pit::real_ms_since_boot() as u32;
    let Some(average) = METER.lock().sample(now, packs, online) else { return };
    let unit = |pack: &[u32; 5]| match pack[4] { 0 => "mW", 1 => "mA", _ => "(unknown unit) " };
    for (i, pack) in packs.iter().enumerate().filter(|(_, p)| consumption::here(p)) {
        let mut more = [u32::MAX; 3];
        unsafe { anyos_power_details(i as u32, &mut more) };
        let unit = unit(pack);
        crate::serial_println!(
            "[ACPI] battery {}: {} of {} {}h, {} when new, uses {} {} at {} mV{}",
            i, Known(pack[2]), Known(pack[3]), unit, Known(more[2]), Known(more[0]), unit, Known(more[1]),
            if online == 1 { ", mains power" } else { "" },
        );
    }
    if let Some((rate, pack)) = average.zip(packs.iter().find(|p| consumption::here(p))) {
        crate::serial_println!("[ACPI] battery: {} {} on average since mains power ended", rate, unit(pack));
    }
}

/// Read batteries and adapter. True if the controller missed its deadline.
fn sample(dynamic: bool) -> bool {
    let fallback = SUPPLIES.lock().static_power();
    let mut stalled = false;
    let status = if dynamic {
        let mut packs = [[u32::MAX; 5]; 8];
        let mut online = u32::MAX;
        let count = unsafe { anyos_power_read(packs.as_mut_ptr(), &mut online) };
        stalled = unsafe { anyos_power_stalled() } != 0;
        let packs = &packs[..(count as usize).min(8)];
        log_consumption(packs, online);
        battery::Sources::firmware_sample(packs, online)
    } else {
        let mut cache = [None; 256];
        let mut failed = false;
        fallback.sample(|offset| {
            if failed { return None; }
            let entry = &mut cache[offset as usize];
            if entry.is_none() {
                *entry = read_ec(offset);
                failed = entry.is_none();
            }
            *entry
        })
    };
    if let Some(data) = status {
        let now = super::pit::real_ms_since_boot();
        // Some firmware has several adapters and reports only one of them. So the
        // battery must be in use as well (bit 0 of its state).
        super::power::set_on_battery(data[2] == 0 && data[3] <= 7 && data[3] & 1 != 0);
        *POWER.lock() = Some((now, data));
    }
    stalled
}

/// System management interrupts since power-on, 0 where nothing counts them.
fn firmware_interrupts() -> u32 {
    let vendor = core::arch::x86_64::__cpuid(0).ebx;
    let one = core::arch::x86_64::__cpuid(1);
    // Family 6 since Nehalem, not in a virtual machine
    let model = one.eax >> 4 & 15 | one.eax >> 12 & 0xf0;
    if vendor != 0x756e_6547 || one.eax >> 8 & 15 != 6 || one.ecx >> 31 != 0 || model < 0x1a
        || matches!(model, 0x1c | 0x26 | 0x27 | 0x35 | 0x36) // First Atoms
    {
        return 0;
    }
    unsafe { crate::arch::x86::power::rdmsr(0x34) as u32 }
}

/// The interpreter and EC are owned by this thread after boot discovery.
/// No locks are held while reading hardware, running AML or sleeping.
pub(crate) extern "C" fn power_worker() {
    const POLL_MS: u32 = 5000;
    events::allow_methods();
    let dynamic = unsafe { anyos_power_init(read_ec_byte, write_ec_byte) } != 0;
    DYNAMIC.store(dynamic, core::sync::atomic::Ordering::Relaxed);
    let events = events::start();
    let fallback = SUPPLIES.lock().static_power();
    // Only a permanently empty inventory can terminate this worker. A
    // missing runtime sample expires the snapshot, never the polling loop.
    if !events && !dynamic && fallback.sample(|_| None).is_none() {
        return crate::task::scheduler::exit_current(0);
    }
    let mut pause = POLL_MS;
    let mut reports = 8;
    sleep::serving();
    loop {
        // Leave a controller that missed its deadline alone for longer.
        let (start, before) = (super::pit::real_ms_since_boot(), firmware_interrupts());
        let stalled = sample(dynamic);
        let took = super::pit::real_ms_since_boot().wrapping_sub(start);
        // Leave a controller that missed its deadline alone for longer. The
        // firmware may stop all processors during the readings, so slow ones
        // come less often too, but before the last snapshot expires.
        pause = match (stalled, took) {
            (true, _) => (pause * 2).min(60_000),
            (_, 50..) => 15_000,
            _ => POLL_MS,
        };
        if took >= 50 && reports > 0 {
            reports -= 1;
            crate::serial_println!(
                "[ACPI] battery reading took {} ms, {} firmware interrupts",
                took,
                firmware_interrupts().wrapping_sub(before)
            );
        }
        events::wait(pause);
        events::settled();
    }
}

/// Sysinfo reads a snapshot. Slow or stuck firmware cannot block callers
/// or leave a stale charge level visible indefinitely.
pub fn power_sources() -> Option<[u32; 5]> {
    let (then, mut data) = (*POWER.lock())?;
    if super::pit::real_ms_since_boot().wrapping_sub(then) > 20_000 {
        data[1..].fill(u32::MAX);
    }
    Some(data)
}
