//! AAVMF entry on QEMU virt. The payload layout is the same as the x86
//! loader's. Only the two reserved physical addresses differ.
use crate::boot_info::{
    BootInfo, E820Entry, E820_TYPE_ACPI_RECLAIMABLE, E820_TYPE_RESERVED, E820_TYPE_USABLE,
};
use core::mem::size_of;

pub(crate) const HANDOFF: u64 = 0x403f_f000;
const MAP: u64 = 0x403f_9000;
/// A page of its own. The one of BootInfo has other optional records.
const SEED: u64 = 0x403f_8000;
/// Must match the loader.
const SEED_MARK: u64 = u64::from_le_bytes(*b"anyOSrng");
const KERNEL: u64 = 0x4040_0000;
const LIMIT: u64 = 0x8000_0000;
const PAGE: u64 = 4096;
const MAX_ENTRIES: usize = ((HANDOFF - MAP) as usize) / size_of::<E820Entry>();
const E820_ACPI_NVS: u32 = 4;
const _: () = assert!(size_of::<BootInfo>() == 248 && MAX_ENTRIES == 1024);

#[derive(Clone, Copy)]
pub(crate) struct RamFb {
    pub phys: u64,
    pub pitch: u32,
    pub width: u32,
    pub height: u32,
}

pub(crate) struct Handoff<'a> {
    pub info: &'a BootInfo,
    map: &'a [E820Entry],
    pub ram_end: u64,
    pub fb: Option<RamFb>,
}

impl<'a> Handoff<'a> {
    fn parse(info: &'a BootInfo, map: &'a [E820Entry], kernel_end: u64) -> Option<Self> {
        if !info.validate() || info.boot_mode != 1 || u64::from(info.kernel_phys_start) != KERNEL
            || u64::from(info.kernel_phys_end) < kernel_end
            || u64::from(info.memory_map_addr) != MAP
            || !(1..=MAX_ENTRIES).contains(&map.len()) || info.memory_map_count as usize != map.len()
        {
            return None;
        }
        // The ARM allocator uses a contiguous prefix and reserves everything
        // through _kernel_end, including BootInfo and the E820 array. A hole
        // or a firmware-owned page must terminate that prefix permanently.
        let mut end = MAP;
        let mut previous = 0;
        for entry in map {
            let base = entry.base_addr;
            let limit = base.checked_add(entry.length)?;
            if base < previous || limit == base || (base | limit) % PAGE != 0 {
                return None;
            }
            previous = limit;
            if base <= end && end < limit && entry.entry_type == E820_TYPE_USABLE {
                end = limit.min(LIMIT);
            }
        }
        let fb = framebuffer(info, map);
        if let Some(fb) = fb {
            end = end.min(fb.phys);
        }
        if end < 0x4400_0000 || end < u64::from(info.kernel_phys_end) {
            return None;
        }
        let this = Self { info, map, ram_end: end, fb };
        this.acpi(u64::from(info.rsdp_addr), 36).then_some(this)
    }

    pub(super) fn acpi(&self, addr: u64, len: usize) -> bool {
        addr >= self.ram_end && addr.checked_add(len as u64).is_some_and(|end| {
            end <= LIMIT && self.map.iter().any(|entry| {
                matches!(entry.entry_type, E820_TYPE_ACPI_RECLAIMABLE | E820_ACPI_NVS)
                    && entry.base_addr <= addr && end <= entry.base_addr + entry.length
            })
        })
    }
}

// ramfb is a page-aligned BGRX buffer in RAM. Do not treat arbitrary PCI
// apertures as RAM, or expose an ACPI table to the compositor.
fn framebuffer(info: &BootInfo, map: &[E820Entry]) -> Option<RamFb> {
    let phys = info.framebuffer_addr64;
    let (width, height, pitch) = (info.framebuffer_width, info.framebuffer_height, info.framebuffer_pitch);
    if phys < u64::from(info.kernel_phys_end) || phys % PAGE != 0
        || phys as u32 != info.framebuffer_addr || info.framebuffer_bpp != 32
        || !(320..=8192).contains(&width) || !(200..=4320).contains(&height)
        || pitch % 4 != 0 || pitch < width * 4 || pitch > 32768
    {
        return None;
    }
    let bytes = u64::from(pitch) * u64::from(height);
    let end = phys.checked_add(bytes.next_multiple_of(PAGE))?;
    if end > LIMIT || bytes > 64 << 20 || !map.iter().any(|entry| {
        matches!(entry.entry_type, E820_TYPE_RESERVED | E820_TYPE_USABLE)
            && entry.base_addr <= phys && end <= entry.base_addr + entry.length
    }) {
        return None;
    }
    Some(RamFb { phys, pitch, width, height })
}

/// The random seed of the firmware, once. Without its mark the page is not ours.
pub(super) fn take_seed() -> Option<[u8; super::entropy::SEED]> {
    let mark = SEED as *mut u64;
    let place = (SEED + 8) as *mut [u8; super::entropy::SEED];
    // SAFETY: boot.S maps all RAM, and with the mark the loader has allocated
    // the page for this. Nobody can read the seed there later.
    unsafe {
        if mark.read_volatile() != SEED_MARK { return None; }
        let seed = place.read_volatile();
        mark.write_volatile(0);
        place.write_volatile([0; super::entropy::SEED]);
        Some(seed)
    }
}

/// Only used on the explicit UEFI entry during bootstrap. boot.S identity
/// maps the complete input area. Bound the count before creating a slice.
pub(crate) fn read() -> Option<Handoff<'static>> {
    extern "C" { static _kernel_end: u8; }
    let info = unsafe { &*(HANDOFF as *const BootInfo) };
    if u64::from(info.memory_map_addr) != MAP || info.memory_map_count as usize > MAX_ENTRIES {
        return None;
    }
    let kernel_end = core::ptr::addr_of!(_kernel_end) as u64
        - crate::memory::virtual_mem::PHYS_TO_VIRT_OFFSET;
    Handoff::parse(info, unsafe { info.memory_map() }, kernel_end)
}
