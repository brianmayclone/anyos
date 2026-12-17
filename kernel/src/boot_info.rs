//! Boot information passed from the stage 2 bootloader.
//!
//! Contains the E820 memory map, framebuffer parameters, and kernel
//! physical address range populated by the bootloader before entering
//! protected mode.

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
