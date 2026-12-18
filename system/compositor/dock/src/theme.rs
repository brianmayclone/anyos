//! Dock theme constants — colors, fonts, dimensions.

use crate::settings::DockSettings;

// ── Dynamic geometry ──

/// Computed dock geometry derived from [`DockSettings`].
pub struct DockGeometry {
    pub icon_size: u32,
    pub dock_height: u32,
    pub tooltip_h: u32,
    pub margin: u32,
    pub total_h: u32,
    pub icon_spacing: u32,
    pub h_padding: u32,
    pub border_radius: i32,
    pub position: u32,
}

impl DockGeometry {
    /// Compute geometry from settings.
    pub fn from_settings(s: &DockSettings) -> Self {
        let icon_size = s.icon_size;
        let dock_height = icon_size + 16;
        let tooltip_h = 28u32;
        // Magnified icons grow above the pill; reserve space for overflow + tooltip
        let mag_overflow = if s.magnification && s.mag_size > icon_size {
            s.mag_size - icon_size
        } else {
            0
        };
        let margin = 8 + tooltip_h + mag_overflow;
        let total_h = dock_height + margin + EDGE_GAP as u32;
        let icon_spacing = (icon_size / 4).clamp(6, 16);
        let h_padding = 14u32;
        let br = (icon_size / 3) as i32;
        let border_radius = br.clamp(8, 24);
        Self {
            icon_size,
            dock_height,
            tooltip_h,
            margin,
            total_h,
            icon_spacing,
            h_padding,
            border_radius,
            position: s.position,
        }
    }
}

static mut GEOMETRY: Option<DockGeometry> = None;

/// Get the current dock geometry (must call `set_geometry` first).
pub fn geometry() -> &'static DockGeometry {
    unsafe { GEOMETRY.as_ref().unwrap() }
}

/// Set the dock geometry (call on startup and when settings change).
pub fn set_geometry(g: DockGeometry) {
    unsafe { GEOMETRY = Some(g); }
}

// ── Colors (ARGB) ──

const THEME_ADDR: *const u32 = 0x0400_000C as *const u32;

#[inline(always)]
pub fn is_light() -> bool {
    unsafe { core::ptr::read_volatile(THEME_ADDR) != 0 }
}

#[inline(always)]
pub fn dock_bg() -> u32 {
    match (libanyui_client::theme::glassy_active(), is_light()) {
        (true, true) => 0x50F5F7FF,
        (true, false) => 0x48192139,
        (false, true) => 0xDCF5F7FF,
        (false, false) => 0xCC192139,
    }
}

pub const EDGE_GAP: i32 = 10;

pub fn indicator_color() -> u32 {
    if is_light() { 0xFF1460BE } else { 0xFF8EDFFF }
}
pub const COLOR_TRANSPARENT: u32 = 0x00000000;
pub const COLOR_HIGHLIGHT: u32 = 0x55FFFFFF;
/// Semi-transparent accent color for keyboard focus indicator on dock items.
pub const FOCUS_HIGHLIGHT: u32 = 0x400A84FF;

#[inline(always)]
pub fn tooltip_bg() -> u32 {
    if is_light() { 0xE6F0F0F5 } else { 0xEE131C33 }
}

#[inline(always)]
pub fn tooltip_text() -> u32 {
    if is_light() { 0xFF1D1D1F } else { 0xFFFFFFFF }
}

pub const TOOLTIP_PAD: u32 = 8;

// ── Font ──

pub const FONT_ID: u16 = 0;
pub const FONT_SIZE: u16 = 12;
