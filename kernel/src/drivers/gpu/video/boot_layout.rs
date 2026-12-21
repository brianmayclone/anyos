//! Pure validation for the one-shot PCI boot paths. Ranges are half-open.
use crate::boot_info::{BootInfo, E820Entry, E820_TYPE_RESERVED, UEFI_MMIO, UEFI_RESERVED};
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Stage,
    Amd,
    Nvidia,
    Off,
}

/// Only inspect a secondary P520 on the Intel-driven hybrid display path.
/// live_bar and the boot memory map must also approve each register page.
pub fn hybrid_inventory(mode: Mode, owner: Option<(u8, u8, u8)>, id: (u16, u16), bus: u8) -> bool {
    mode == Mode::Normal && owner == Some((0, 2, 0)) && id == (0x10de, 0x1d34) && bus != 0
}

pub fn mode(raw: &[u8]) -> Mode {
    let line = raw.split(|&v| v == 0).next().unwrap_or(&[]);
    let mut args = line
        .split(u8::is_ascii_whitespace)
        .filter_map(|s| s.strip_prefix(b"gpu="));
    let choice = match args.next() {
        None => Mode::Normal,
        Some(b"stage") => Mode::Stage,
        Some(b"amd") => Mode::Amd,
        Some(b"nvidia") => Mode::Nvidia,
        _ => Mode::Off,
    };
    if args.next().is_some() {
        Mode::Off
    } else {
        choice
    }
}

#[derive(Clone, Copy)]
struct Span {
    start: u64,
    end: u64,
}
impl Span {
    fn new(start: u64, len: u64) -> Option<Self> {
        if len == 0 {
            return None;
        }
        Some(Self {
            start,
            end: start.checked_add(len)?,
        })
    }
    fn overlaps(self, b: Self) -> bool {
        self.start < b.end && b.start < self.end
    }
}

pub struct Map {
    regions: Vec<E820Entry>,
    scanout: Option<Span>,
    kernel: Span,
    limit: u64,
    uefi: bool,
}

impl Map {
    pub fn from_boot(b: &BootInfo, entries: &[E820Entry], phys_bits: u32) -> Option<Self> {
        if !b.validate()
            || entries.is_empty()
            || entries.len() >= 1024
            || !(32..=52).contains(&phys_bits)
        {
            return None;
        }
        let uefi = b.boot_mode == 1;
        let addr = if uefi && b.framebuffer_addr64 != 0 {
            b.framebuffer_addr64
        } else {
            b.framebuffer_addr as u64
        };
        let scanout = if addr == 0 {
            None
        } else {
            Some(Span::new(
                addr,
                b.framebuffer_pitch as u64 * b.framebuffer_height as u64,
            )?)
        };
        let mut regions = Vec::new();
        regions.try_reserve_exact(entries.len()).ok()?;
        for entry in entries {
            if entry.length == 0 {
                continue;
            }
            Span::new(entry.base_addr, entry.length)?;
            regions.push(*entry);
        }
        if regions.is_empty() {
            return None;
        }
        regions.sort_unstable_by_key(|r| r.base_addr);
        let kernel = Span::new(0, u64::from(b.kernel_phys_end).max(0x200000))?;
        Some(Self {
            regions,
            scanout,
            kernel,
            limit: 1u64 << phys_bits,
            uefi,
        })
    }

    fn available(&self, s: Span) -> bool {
        s.end <= self.limit
            && !self.kernel.overlaps(s)
            && self.scanout.is_none_or(|f| !f.overlaps(s))
    }

    /// MMIO may reside in a hole. Never map a BAR over usable memory,
    /// ACPI, EFI runtime code, the loader image or the current framebuffer.
    pub fn mmio(&self, base: u64, bytes: u64) -> bool {
        let Some(s) = Span::new(base, bytes) else {
            return false;
        };
        self.available(s)
            && self.regions.iter().all(|r| {
                !s.overlaps(Span {
                    start: r.base_addr,
                    end: r.base_addr + r.length,
                }) || (r.entry_type == E820_TYPE_RESERVED
                    && (!self.uefi || matches!(r.acpi_extended, UEFI_MMIO | UEFI_RESERVED)))
            })
    }

    /// UMA must be fully covered by explicit EfiReservedMemoryType entries,
    /// with no holes or conflicting descriptions. This alone does not grant
    /// ownership. The AMD driver must independently check MC and ATOM usage.
    pub fn uma(&self, base: u64, bytes: u64) -> bool {
        let Some(s) = Span::new(base, bytes) else {
            return false;
        };
        if !self.uefi || !self.available(s) || self.scanout.is_none() || (base | bytes) & 4095 != 0
        {
            return false;
        }
        let mut cursor = s.start;
        for r in &self.regions {
            let item = Span {
                start: r.base_addr,
                end: r.base_addr + r.length,
            };
            if !item.overlaps(s) {
                continue;
            }
            if r.entry_type != E820_TYPE_RESERVED
                || r.acpi_extended != UEFI_RESERVED
                || item.start > cursor
            {
                return false;
            }
            cursor = cursor.max(item.end);
        }
        cursor >= s.end
    }

    pub fn outside_scanout(&self, bar: u64, total: u64, offset: u64, bytes: u64) -> bool {
        let Some(fb) = self.scanout else {
            return false;
        };
        if offset.checked_add(bytes).is_none_or(|end| end > total) {
            return false;
        }
        bar.checked_add(offset)
            .and_then(|b| Span::new(b, bytes))
            .is_some_and(|s| !fb.overlaps(s))
    }
}

/// Decode the register or framebuffer BAR of a type-0 device. Skip the
/// high half of every 64-bit BAR and never size a live BAR by writing it.
pub fn memory_bar(bars: &[u32; 6], index: usize) -> Option<u64> {
    let mut i = 0;
    while i < bars.len() {
        let low = bars[i];
        let wide = low & 7 == 4;
        if i == index {
            if !matches!(low & 7, 0 | 4) {
                return None;
            }
            let hi = if wide { *bars.get(i + 1)? as u64 } else { 0 };
            let base = hi << 32 | u64::from(low & !15);
            return (base >= 0x100000 && base & 4095 == 0).then_some(base);
        }
        i += if wide { 2 } else { 1 };
    }
    None
}

/// Discovery on an independently identified Radeon is limited to the
/// index/data port, CONFIG_MEMSIZE and the firmware readiness indicator.
/// The geometry comes from the driver, never from the discovery data.
pub fn radeon_inventory_page(bars: &[u32; 6], offset: usize) -> Option<u64> {
    if !matches!(offset, 0 | 0x3000 | 0x58000) || bars[5] & 15 != 0 {
        return None;
    }
    let base = memory_bar(bars, 5)?;
    if base % (512 * 1024) != 0 {
        return None;
    }
    base.checked_add(offset as u64)
}

/// Inventory reads use a separate allowlist in the chip driver. The
/// register BAR must pass the same alignment checks as the GSP path.
pub fn nvidia_inventory_page(bars: &[u32; 6], offset: usize) -> Option<u64> {
    if offset % 4096 != 0
        || bars[0] & 8 != 0
        || !(matches!(offset, 0 | 0x21000 | 0x22000 | 0x100000)
            || (0x110000..0x11c000).contains(&offset))
    {
        return None;
    }
    let base = memory_bar(bars, 0)?;
    if base % (16 * 1024 * 1024) != 0 {
        return None;
    }
    base.checked_add(offset as u64)
}

/// The register BAR offsets are bounded by the chip's fixed aperture.
/// Byte offsets above this window and prefetchable BARs are never accepted.
pub fn register_page(
    vendor: u16,
    device: u16,
    bars: &[u32; 6],
    bar: usize,
    offset: usize,
) -> Option<u64> {
    let limit = match (vendor, device, bar) {
        (0x1002, 0x13c0, 5) => 512 * 1024,
        (0x10de, 0x2b85 | 0x2684, 0) => 16 * 1024 * 1024,
        _ => return None,
    };
    if offset >= limit || offset % 4096 != 0 || bars[bar] & 8 != 0 {
        return None;
    }
    let base = memory_bar(bars, bar)?;
    if base % (limit as u64) != 0 {
        return None;
    }
    base.checked_add(offset as u64)
}

/// Reject a stale PCI snapshot before using the physical aperture.
pub fn live_bar(
    vendor: u16,
    device: u16,
    bars: &[u32; 6],
    bar: usize,
    read: impl Fn(u8) -> u32,
) -> bool {
    if memory_bar(bars, bar).is_none() {
        return false;
    }
    let command = read(4);
    if read(0) != (vendor as u32 | ((device as u32) << 16))
        || command == u32::MAX
        || command & 2 == 0
        || read(0x10 + bar as u8 * 4) != bars[bar]
        || (bars[bar] & 7 == 4 && (bar >= 5 || read(0x14 + bar as u8 * 4) != bars[bar + 1]))
    {
        return false;
    }
    // Avoid touching a sleeping device. A malformed capability chain
    // cannot provide evidence of D0.
    if command & (1 << 20) != 0 {
        let mut off = read(0x34) as u8 & !3;
        let mut seen = 0u64;
        while off != 0 {
            let bit = 1u64 << (off / 4);
            if off < 0x40 || seen & bit != 0 {
                return false;
            }
            seen |= bit;
            let cap = read(off);
            if cap == u32::MAX {
                return false;
            }
            if cap & 255 == 1 {
                return off <= 0xf8 && read(off + 4) & 3 == 0;
            }
            off = (cap >> 8) as u8 & !3;
        }
    }
    // Reading the mobile P520 requires positive PMCSR D0 evidence.
    (vendor, device) != (0x10de, 0x1d34)
}
