//! Low-level multi-monitor display API.
//!
//! Wraps the kernel `SYS_DISPLAY_*` syscalls (700–707). Higher-level
//! ergonomic accessors (`Screen::list`, `Screen::primary`) live in
//! `libanyui_client` so GUI apps don't have to depend on this module
//! directly.
//!
//! Output and mode queries are public. Mapping and display events belong
//! to the compositor. The registered layout owner can also set layouts.

use crate::raw::{
    syscall0, syscall1, syscall1_u64, syscall2, syscall2_u64, syscall3, SYS_DISPLAY_FLUSH,
    SYS_DISPLAY_GET_ROTATION, SYS_DISPLAY_LIST, SYS_DISPLAY_MAP_FB, SYS_DISPLAY_POLL_EVENT,
    SYS_DISPLAY_SET_LAYOUT, SYS_REGISTER_DISPLAY_OWNER,
};
use crate::Vec;

/// The second reserved u32 of the uisys export header follows the DPI
/// percentage. Four logical insets fit into one aligned update. Bit 7 of
/// the top byte marks a published value, even with no visible desktop bars.
const UISYS_BASE: u64 = 0x0400_0000;
const SCALE_OFFSET: u32 = 0x14;
const WORK_AREA_OFFSET: u32 = 0x18;

pub fn publish_primary_insets(left: u32, top: u32, right: u32, bottom: u32) {
    let value = u32::from_le_bytes([
        left.min(255) as u8,
        top.min(127) as u8 | 0x80,
        right.min(255) as u8,
        bottom.min(255) as u8,
    ]);
    crate::dll::set_dll_u32(UISYS_BASE, WORK_AREA_OFFSET, value);
}

/// Read the compositor's primary working rectangle in logical pixels.
/// The shared page is mapped for GUI applications. Older compositors leave
/// the header word zero, so the caller can provide a compatible fallback.
pub fn primary_work_area(width: u32, height: u32) -> Option<(u32, u32, u32, u32)> {
    if width == 0 || height == 0 {
        return None;
    }
    let ptr = (UISYS_BASE as usize + WORK_AREA_OFFSET as usize) as *const u32;
    let [left, top, right, bottom] = unsafe { core::ptr::read_volatile(ptr) }.to_le_bytes();
    if top & 0x80 == 0 {
        return None;
    }
    let x = u32::from(left).min(width.saturating_sub(1));
    let y = u32::from(top & 0x7f).min(height.saturating_sub(1));
    let w = width.saturating_sub(x + u32::from(right)).max(1);
    let h = height.saturating_sub(y + u32::from(bottom)).max(1);
    Some((x, y, w, h))
}

/// Read a GUI application's current display scale from the shared UI page.
pub fn primary_scale_percent() -> u32 {
    let ptr = (UISYS_BASE as usize + SCALE_OFFSET as usize) as *const u32;
    unsafe { core::ptr::read_volatile(ptr) }.clamp(100, 300)
}

/// Anchor a raw tray window below the menu bar and clear of a side Dock.
/// TrayClient takes device pixels. The compositor publishes logical insets.
pub fn tray_popup_origin(screen: (u32, u32), popup_width: u32) -> (i32, i32) {
    let scale = primary_scale_percent();
    let logical = |v: u32| (v * 100 + scale / 2) / scale;
    let physical = |v: u32| (v * scale + 50) / 100;
    let (w, h) = (logical(screen.0), logical(screen.1));
    let (left, top, width, _) = primary_work_area(w, h).unwrap_or((0, 25, w, h));
    let right = screen.0.saturating_sub(physical(w.saturating_sub(left + width) + 8));
    (right.saturating_sub(popup_width) as i32, physical(top + 3) as i32)
}

/// Per-output info as returned by `SYS_DISPLAY_LIST`. Wire-compatible
/// with the kernel `DisplayInfoFfi`.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct DisplayInfo {
    pub id: u32,
    pub connected: u32,
    pub current_w: u32,
    pub current_h: u32,
    pub preferred_w: u32,
    pub preferred_h: u32,
    pub refresh_mhz: u32,
    pub bpp: u32,
    pub physical_mm: u32,
    pub edid_hash: u64,
    pub manufacturer: u32,
    pub flags: u32,
    pub mirror_of: u32,
    pub _reserved: [u32; 2],
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    use core::mem::{offset_of, size_of};
    assert!(size_of::<DisplayInfo>() == 72);
    assert!(offset_of!(DisplayInfo, edid_hash) == 40);
    assert!(offset_of!(DisplayInfo, manufacturer) == 48);
    assert!(offset_of!(DisplayInfo, flags) == 52);
    assert!(offset_of!(DisplayInfo, mirror_of) == 56);
    assert!(offset_of!(DisplayInfo, _reserved) == 60);
};

impl DisplayInfo {
    /// Original EDID identity for displayd. Zero on older kernels and
    /// connectors without EDID. Clients address outputs by edid_hash.
    pub fn original_edid_hash(&self) -> u64 {
        self._reserved[0] as u64 | ((self._reserved[1] as u64) << 32)
    }

    pub fn is_connected(&self) -> bool {
        self.connected != 0
    }

    pub fn is_primary(&self) -> bool {
        self.flags & 1 != 0
    }

    pub fn is_mirror(&self) -> bool {
        self.flags & 2 != 0
    }

    pub fn physical_mm_pair(&self) -> (u16, u16) {
        (
            (self.physical_mm & 0xFFFF) as u16,
            (self.physical_mm >> 16) as u16,
        )
    }

    /// 3-letter PNPID from EDID, e.g. `"DEL"` for Dell. May be empty if
    /// EDID was unavailable.
    pub fn manufacturer_str(&self) -> [u8; 3] {
        let bytes = self.manufacturer.to_le_bytes();
        [bytes[0], bytes[1], bytes[2]]
    }
}

/// Wire-compatible with the kernel `LayoutEntryFfi`.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct LayoutEntry {
    pub id: u32,
    pub virtual_x: i32,
    pub virtual_y: i32,
    pub mode_w: u32,
    pub mode_h: u32,
    pub mode_refresh_mhz: u32,
    pub scale: u32,
    pub flags: u32,
    pub mirror_of: u32,
}

impl LayoutEntry {
    /// `mirror_of` value meaning "not a mirror".
    pub const NO_MIRROR: u32 = u32::MAX;

    /// `flags` bit 0: this output is the primary one.
    pub const FLAG_PRIMARY: u32 = 1 << 0;
    /// `flags` bit 1: reserved for "is mirror entry" (legacy, derived from
    /// `mirror_of != NO_MIRROR` instead).
    /// `flags` bits 4..6: rotation in 90° steps.
    /// 00 = 0° (landscape), 01 = 90° (portrait, ccw),
    /// 10 = 180° (landscape flipped), 11 = 270° (portrait flipped).
    pub const FLAG_ROTATION_SHIFT: u32 = 4;
    pub const FLAG_ROTATION_MASK: u32 = 0b11 << Self::FLAG_ROTATION_SHIFT;

    /// Extract the rotation field from a flags word: 0..=3.
    pub fn rotation_from_flags(flags: u32) -> u32 {
        (flags & Self::FLAG_ROTATION_MASK) >> Self::FLAG_ROTATION_SHIFT
    }

    /// Insert a rotation value (0..=3) into a flags word.
    pub fn flags_with_rotation(flags: u32, rotation: u32) -> u32 {
        (flags & !Self::FLAG_ROTATION_MASK) | ((rotation & 0b11) << Self::FLAG_ROTATION_SHIFT)
    }

    /// Convenience: a 90° rotation swaps the logical width and height.
    pub fn rotation_swaps_dimensions(rotation: u32) -> bool {
        rotation == 1 || rotation == 3
    }

    pub fn primary(id: u32, x: i32, y: i32, w: u32, h: u32) -> Self {
        Self {
            id,
            virtual_x: x,
            virtual_y: y,
            mode_w: w,
            mode_h: h,
            mode_refresh_mhz: 60_000,
            scale: 100,
            flags: 1,
            mirror_of: Self::NO_MIRROR,
        }
    }

    pub fn secondary(id: u32, x: i32, y: i32, w: u32, h: u32) -> Self {
        Self {
            id,
            virtual_x: x,
            virtual_y: y,
            mode_w: w,
            mode_h: h,
            mode_refresh_mhz: 60_000,
            scale: 100,
            flags: 0,
            mirror_of: Self::NO_MIRROR,
        }
    }
}

/// Per-output framebuffer mapping returned by `SYS_DISPLAY_MAP_FB`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FbMapInfo {
    pub fb_addr: u32,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
}

/// One drained display event from `SYS_DISPLAY_POLL_EVENT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayEvent {
    None,
    HotplugChanged,
    PreferredModeChanged { output: u32 },
    LayoutApplied { scale: u32, remap: bool },
}

/// Enumerate all advertised display outputs. Returns up to `max` entries.
/// On error returns an empty Vec.
pub fn list(max: usize) -> Vec<DisplayInfo> {
    let max = max.min(16);
    let mut buf: Vec<DisplayInfo> = Vec::with_capacity(max);
    for _ in 0..max {
        buf.push(DisplayInfo::default());
    }
    let count =
        unsafe { crate::raw::syscall2(SYS_DISPLAY_LIST, buf.as_mut_ptr() as u64, max as u64) };
    if count == u32::MAX {
        return Vec::new();
    }
    buf.truncate(count as usize);
    buf
}

/// Return the physical modes of one connected output, ordered by width
/// and height. The preferred mode is a hint, not a maximum resolution.
pub fn modes(output_id: u32) -> Vec<(u32, u32)> {
    let mut pairs = [[0u32; 2]; 64];
    let count = syscall3(
        crate::raw::SYS_DISPLAY_MODES,
        output_id as u64,
        pairs.as_mut_ptr() as u64,
        pairs.len() as u64,
    ) as usize;
    if count > pairs.len() {
        return Vec::new();
    }
    let mut modes: Vec<_> = pairs[..count].iter().map(|&[w, h]| (w, h)).collect();
    modes.sort_unstable();
    modes.dedup();
    modes
}

/// Atomically apply a complete layout. Returns 0 on success, a non-zero
/// `LayoutError::code()` on validation failure (current layout is
/// preserved), or `u32::MAX` on hard error.
pub fn set_layout(entries: &[LayoutEntry]) -> u32 {
    if entries.is_empty() || entries.len() > 32 {
        return u32::MAX;
    }
    syscall2(
        SYS_DISPLAY_SET_LAYOUT,
        entries.as_ptr() as u64,
        entries.len() as u64,
    )
}

/// Map output `output_id`'s framebuffer into the calling process's
/// address space at a per-output base (kernel uses 0x2000_0000 + id*64 MiB).
pub fn map_fb(output_id: u32) -> Option<FbMapInfo> {
    let mut info = FbMapInfo::default();
    let r = syscall2(
        SYS_DISPLAY_MAP_FB,
        output_id as u64,
        &mut info as *mut FbMapInfo as u64,
    );
    if r == 0 {
        Some(info)
    } else {
        None
    }
}

/// Transfer + flush a rect on `output_id`. Coordinates clamped at the
/// kernel; out-of-range rects are silently no-op.
pub fn flush(output_id: u32, x: u32, y: u32, w: u32, h: u32) -> u32 {
    let xy = ((x & 0xFFFF) << 16) | (y & 0xFFFF);
    let wh = ((w & 0xFFFF) << 16) | (h & 0xFFFF);
    syscall3(SYS_DISPLAY_FLUSH, output_id as u64, xy as u64, wh as u64)
}

/// Register the calling process as the display-layout owner.
/// First-caller-wins; the compositor is expected to spawn a single
/// trusted displayd before any other process can grab this slot.
/// Returns 0 on success, `u32::MAX` if already taken.
pub fn register_owner() -> u32 {
    syscall0(SYS_REGISTER_DISPLAY_OWNER)
}

/// Read the current rotation for `output_id` in 90° steps. 0 = native
/// landscape (no rotation), 1 = 90° CCW (portrait), 2 = 180°, 3 = 270°.
/// Returns 0 for unknown ids — never traps the caller. The compositor
/// queries this when binding a new framebuffer mapping so it can set up
/// rotated blits.
pub fn get_rotation(output_id: u32) -> u32 {
    let r = syscall1(SYS_DISPLAY_GET_ROTATION, output_id as u64);
    if r == u32::MAX {
        0
    } else {
        r & 0b11
    }
}

/// Drain one display event. Returns `DisplayEvent::None` if no event is
/// pending.
pub fn poll_event() -> DisplayEvent {
    let raw = syscall1(SYS_DISPLAY_POLL_EVENT, u32::from_le_bytes(*b"DPI1") as u64);
    let _ = syscall1_u64;
    let _ = syscall2_u64;
    match raw & 0xFF {
        0 => DisplayEvent::None,
        1 => DisplayEvent::HotplugChanged,
        2 => DisplayEvent::PreferredModeChanged {
            output: (raw >> 8) & 0xFF,
        },
        3 => DisplayEvent::LayoutApplied {
            scale: (raw >> 8) & 0xFFFF,
            remap: raw & (1 << 24) == 0,
        },
        _ => DisplayEvent::None,
    }
}
