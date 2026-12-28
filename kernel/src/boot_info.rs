//! Boot information passed from the stage 2 bootloader.
//!
//! Contains the E820 memory map, framebuffer parameters, and kernel
//! physical address range populated by the bootloader before entering
//! protected mode.

#[cfg(target_arch = "x86_64")]
#[path = "boot_info/smbios.rs"]
mod smbios;

#[cfg(target_arch = "x86_64")]
#[path = "boot_info/pci.rs"]
pub(crate) mod pci;

#[cfg(target_arch = "x86_64")]
#[path = "boot_info/lpss.rs"]
mod lpss;
#[cfg(target_arch = "x86_64")]
#[path = "boot_info/pmt.rs"]
pub(crate) mod pmt;

#[cfg(all(test, target_arch = "x86_64"))]
#[path = "boot_info/tests.rs"]
mod tests;

use core::sync::atomic::{AtomicU64, Ordering};
#[cfg(target_arch = "x86_64")]
static LPSS_BAR: AtomicU64 = AtomicU64::new(0);

#[cfg(target_arch = "x86_64")]
pub(crate) fn lpss_bar() -> Option<u64> {
    let address = LPSS_BAR.load(Ordering::Relaxed);
    (address != 0).then_some(address)
}

static INSTALLED_KIB: AtomicU64 = AtomicU64::new(0);

/// Disk signature and partition table of the drive that the BIOS started. Zero
/// with UEFI and with an older stage 2.
#[cfg(target_arch = "x86_64")]
static START_TABLE: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
#[cfg(target_arch = "x86_64")]
const START_TABLE_AT: usize = 512 - 9 * 8;
/// Where stage 2 leaves it, behind eight bytes that say so.
#[cfg(target_arch = "x86_64")]
const START_TABLE_KEPT: *const u64 = 0x2e00 as _;

/// Whether this is the first sector of the drive that the BIOS started. The
/// BIOS counts drives in its own order, so their number says nothing here.
#[cfg(target_arch = "x86_64")]
pub(crate) fn is_start_sector(sector: &[u8; 512]) -> bool {
    sector[510..] == [0x55, 0xaa]
        && sector[START_TABLE_AT..].chunks_exact(8).zip(&START_TABLE).all(|(bytes, kept)| {
            u64::from_le_bytes(bytes.try_into().unwrap()) == kept.load(Ordering::Relaxed)
        })
}

#[cfg(target_arch = "x86_64")]
static SMBIOS_ADDRESS: AtomicU64 = AtomicU64::new(0);
#[cfg(target_arch = "x86_64")]
static SMBIOS_SHAPE: AtomicU64 = AtomicU64::new(0); // version above the length

/// Physical address, length and version of the SMBIOS structure table.
#[cfg(target_arch = "x86_64")]
pub(crate) fn smbios_location() -> Option<(u64, usize, u32)> {
    let address = SMBIOS_ADDRESS.load(Ordering::Relaxed);
    let shape = SMBIOS_SHAPE.load(Ordering::Relaxed);
    (address != 0).then_some((address, shape as u32 as usize, (shape >> 32) as u32))
}

/// Firmware-reported capacity of installed system memory, independent of
/// reserved pages, the allocator's current limit and free memory.
pub fn installed_memory_kib() -> Option<u64> {
    let value = INSTALLED_KIB.load(Ordering::Relaxed);
    (value != 0).then_some(value)
}

/// # Safety
/// Called on the bootstrap CPU with the loader's mapped handoff block.
/// Only tagged UEFI loaders append the eight-byte capacity to the 248-byte
/// legacy prefix. Older loaders leave byte 31 clear. The BIOS path runs
/// while the low identity map still covers stage 2's E820 page and BIOS ROM.
#[cfg(target_arch = "x86_64")]
pub(crate) unsafe fn capture_installed_memory(address: u64) {
    let info = &*(address as *const BootInfo);
    let lpss_address = if info.validate() && info.boot_mode == 1 && matches!(info._padding, lpss::TAG | pmt::WITH_LPSS) {
        let snapshot = ((address as usize + lpss::OFFSET) as *const lpss::Snapshot).read_unaligned();
        snapshot.address()
    } else {
        None
    };
    LPSS_BAR.store(lpss_address.unwrap_or(0), Ordering::Relaxed);
    if info.validate() && info.boot_mode == 0 && START_TABLE_KEPT.read_volatile() == u64::from_le_bytes(*b"ANYOBOOT") {
        for (i, kept) in START_TABLE.iter().enumerate() {
            kept.store(START_TABLE_KEPT.add(1 + i).read_volatile(), Ordering::Relaxed);
        }
    }
    let mut location = None;
    // Firmware tables never share a page with memory the kernel may allocate.
    if info.validate() && info.boot_mode == 1 {
        let record = ((address as usize + smbios::OFFSET) as *const smbios::Handoff).read_unaligned();
        location = record.location().filter(|l| {
            let end = l.address + l.length as u64;
            !info.memory_map().iter().any(|e| {
                let (kind, base, length) = (e.entry_type, e.base_addr, e.length);
                kind == E820_TYPE_USABLE && l.address < base.saturating_add(length) && base < end
            })
        });
    }
    let value = match (info.validate(), info.boot_mode, info._padding) {
        (true, 1, smbios::MEMORY_TAG | pci::TAG | lpss::TAG | pmt::TAG | pmt::WITH_LPSS) => {
            let kib = ((address as *const BootInfo).add(1) as *const u64).read_unaligned();
            (kib <= smbios::MAX_CAPACITY_KIB).then_some(kib)
        }
        (true, 0, 0) => {
            // Stage 2 owns the E820 page at 0x1000. Require an explicit
            // firmware reservation before entering the legacy scan window.
            let count = info.memory_map_count as usize;
            if info.memory_map_addr == 0x1000
                && (1..=4096 / core::mem::size_of::<E820Entry>()).contains(&count)
                && info.memory_map().iter().any(|e| {
                    e.entry_type == E820_TYPE_RESERVED
                        && e.base_addr <= smbios::ROM_START
                        && e.base_addr
                            .checked_add(e.length)
                            .is_some_and(|end| end >= 0x100000)
                })
            {
                let found = smbios::legacy_rom(core::slice::from_raw_parts(
                    smbios::ROM_START as *const u8,
                    0x10000,
                ));
                location = found.map(|(_, location)| location);
                found.map(|(kib, _)| kib)
            } else {
                None
            }
        }
        _ => None,
    };
    INSTALLED_KIB.store(value.unwrap_or(0), Ordering::Relaxed);
    SMBIOS_ADDRESS.store(location.map_or(0, |l| l.address), Ordering::Relaxed);
    SMBIOS_SHAPE.store(location.map_or(0, |l| l.length as u64 | (l.version as u64) << 32), Ordering::Relaxed);
}

/// Information block passed from the stage 2 bootloader at a known physical address.
///
/// All fields are populated before the jump to `kernel_main`. The struct
/// is validated via a magic signature ([`BOOT_INFO_MAGIC`]).
#[repr(C, packed)]
pub struct BootInfo {
    pub magic: u32,
    pub memory_map_addr: u32,
    pub memory_map_count: u32,
    pub framebuffer_addr: u32,
    pub framebuffer_pitch: u32,
    pub framebuffer_width: u32,
    pub framebuffer_height: u32,
    pub framebuffer_bpp: u8,
    pub boot_drive: u8,
    /// Boot mode: 0 = Legacy BIOS, 1 = UEFI.
    pub boot_mode: u8,
    pub _padding: u8,
    pub kernel_phys_start: u32,
    pub kernel_phys_end: u32,
    /// Physical address of the ACPI RSDP (set by UEFI bootloader, 0 for BIOS).
    pub rsdp_addr: u32,
    /// Boot parameters string from boot.cfg (null-terminated, 64 bytes).
    pub boot_params: [u8; 64],
    /// EDID data read by the bootloader via VBE DDC (128 bytes).
    pub edid_data: [u8; 128],
    /// 1 if EDID was successfully read by the bootloader, 0 otherwise.
    pub edid_valid: u8,
    /// Former padding. A tag, bus number and PCI devfn of the GOP owner.
    pub gop_pci: [u8; 3],
    /// Full 64-bit framebuffer physical address for UEFI GOP.
    ///
    /// `framebuffer_addr` remains for the legacy BIOS layout and old low
    /// framebuffers; UEFI fills this field so GOP buffers above 4 GiB are not
    /// truncated during kernel handoff.
    pub framebuffer_addr64: u64,
}

/// Magic value (`"ANYO"` in ASCII) used to validate the boot info struct.
pub const BOOT_INFO_MAGIC: u32 = 0x414E594F; // "ANYO"

/// A single entry from the BIOS INT 15h, AX=E820h memory map.
#[repr(C, packed)]
#[derive(Copy, Clone)]
pub struct E820Entry {
    pub base_addr: u64,
    pub length: u64,
    pub entry_type: u32,
    pub acpi_extended: u32,
}

/// The UEFI loader preserves these two distinctions in acpi_extended.
/// Older loaders leave zero, which cannot establish UMA ownership.
pub const UEFI_RESERVED: u32 = 0x5545_0001;
pub const UEFI_MMIO: u32 = 0x5545_0003;

/// E820 memory type: usable RAM.
pub const E820_TYPE_USABLE: u32 = 1;
/// E820 memory type: reserved by firmware.
pub const E820_TYPE_RESERVED: u32 = 2;
/// E820 memory type: ACPI reclaimable (can be freed after parsing ACPI tables).
pub const E820_TYPE_ACPI_RECLAIMABLE: u32 = 3;

impl BootInfo {
    pub fn gop_owner(&self) -> Option<(u8, u8, u8)> {
        let [tag, bus, devfn] = self.gop_pci;
        (self.validate() && self.boot_mode == 1 && tag == 0xb7)
            .then_some((bus, devfn >> 3, devfn & 7))
    }

    /// Returns `true` if the magic field matches [`BOOT_INFO_MAGIC`].
    pub fn validate(&self) -> bool {
        self.magic == BOOT_INFO_MAGIC
    }

    /// Returns the E820 memory map as a slice.
    ///
    /// # Safety
    /// The caller must ensure `memory_map_addr` points to valid, mapped memory
    /// containing `memory_map_count` entries.
    pub unsafe fn memory_map(&self) -> &[E820Entry] {
        let addr = self.memory_map_addr;
        let count = self.memory_map_count;
        core::slice::from_raw_parts(addr as *const E820Entry, count as usize)
    }
}
