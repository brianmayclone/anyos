//! Theme — color palette, theme switching, and button animation helpers.

/// Address of the `theme` field in the uisys.dlib export struct.
/// RO pages are shared across all processes — reads via volatile, writes via syscall.
const UISYS_BASE: u64 = 0x0400_0000;
const UISYS_THEME_OFFSET: u32 = 0x0C; // offset of `theme` field in export struct
const UISYS_THEME_ADDR: *const u32 =
    (UISYS_BASE as usize + UISYS_THEME_OFFSET as usize) as *const u32;

/// Cached theme value — refreshed once per frame via `refresh_theme_cache()`.
static mut CACHED_IS_LIGHT: bool = false;

/// Refresh the cached theme value from the shared DLIB page.
/// Called once per frame in the render loop — avoids 28K+ volatile reads per menubar render.
pub(crate) fn refresh_theme_cache() {
    unsafe {
        CACHED_IS_LIGHT = core::ptr::read_volatile(UISYS_THEME_ADDR) != 0;
    }
}

/// Read the cached theme (0 = dark, 1 = light).
#[inline(always)]
pub(crate) fn is_light() -> bool {
    unsafe { CACHED_IS_LIGHT }
}

/// Set the theme via kernel-mediated write to the shared RO DLIB page.
pub fn set_theme(value: u32) {
    anyos_std::dll::set_dll_u32(UISYS_BASE, UISYS_THEME_OFFSET, value);
}

// ── Font Smoothing ────────────────────────────────────────────────────────

const UISYS_FONT_SMOOTHING_OFFSET: u32 = 0x10;

// ── DPI Scale Factor ─────────────────────────────────────────────────────

const UISYS_SCALE_OFFSET: u32 = 0x14;

/// Cached scale factor — refreshed once per frame via `refresh_scale_cache()`.
static CACHED_SCALE: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(100);

/// Refresh the cached scale factor from the shared DLIB page.
/// Called once per frame in the render loop alongside `refresh_theme_cache()`.
pub(crate) fn refresh_scale_cache() {
    unsafe {
        let v = core::ptr::read_volatile(
            (UISYS_BASE as usize + UISYS_SCALE_OFFSET as usize) as *const u32,
        );
        CACHED_SCALE.store(if (100..=300).contains(&v) { v } else { 100 }, core::sync::atomic::Ordering::Relaxed);
    }
}

/// Current DPI scale factor as percentage (100 = 1x, 200 = 2x, etc.).
#[inline(always)]
pub(crate) fn scale_factor() -> u32 {
    CACHED_SCALE.load(core::sync::atomic::Ordering::Relaxed)
}

/// Scale a u32 pixel value by the current DPI factor (with rounding).
#[inline(always)]
pub(crate) fn scale(val: u32) -> u32 {
    (val * scale_factor() + 50) / 100
}

/// Scale an i32 pixel value by the current DPI factor (with rounding).
#[inline(always)]
pub(crate) fn scale_i32(val: i32) -> i32 {
    ((val as i64 * scale_factor() as i64 + val.signum() as i64 * 50) / 100) as i32
}

/// Reverse-scale a physical pixel value to logical pixels.
#[inline(always)]
#[allow(dead_code)]
pub(crate) fn unscale(val: i32) -> i32 {
    let s = scale_factor() as i64;
    ((val as i64 * 100 + val.signum() as i64 * (s / 2)) / s) as i32
}

/// Scale a font size from logical to physical pixels.
#[inline(always)]
pub(crate) fn scale_font(logical_size: u16) -> u16 {
    ((logical_size as u32 * scale_factor() + 50) / 100) as u16
}

/// Set the DPI scale factor via kernel-mediated write to the shared RO DLIB page.
///
/// percent: 100–300 in steps of 25. Values outside range are clamped.
pub fn set_scale_factor(percent: u32) {
    let clamped = percent.max(100).min(300);
    // Round to nearest multiple of 25.
    let rounded = ((clamped + 12) / 25) * 25;
    anyos_std::dll::set_dll_u32(UISYS_BASE, UISYS_SCALE_OFFSET, rounded);
    CACHED_SCALE.store(rounded, core::sync::atomic::Ordering::Relaxed);
}

/// Read the current scale factor from the shared DLIB page (uncached).
pub fn read_scale_factor() -> u32 {
    let v = unsafe {
        core::ptr::read_volatile((UISYS_BASE as usize + UISYS_SCALE_OFFSET as usize) as *const u32)
    };
    if v >= 100 && v <= 300 {
        v
    } else {
        100
    }
}

/// Set the font smoothing mode via kernel-mediated write to the shared RO DLIB page.
///
/// mode: 0 = no smoothing, 1 = greyscale AA (default), 2 = subpixel LCD.
pub fn set_font_smoothing(mode: u32) {
    anyos_std::dll::set_dll_u32(UISYS_BASE, UISYS_FONT_SMOOTHING_OFFSET, mode.min(2));
}

/// Read the current font smoothing mode from the shared DLIB page.
pub fn read_font_smoothing() -> u32 {
    unsafe {
        core::ptr::read_volatile(
            (UISYS_BASE as usize + UISYS_FONT_SMOOTHING_OFFSET as usize) as *const u32,
        )
    }
}

// ── Desktop Background ─────────────────────────────────────────────────────

pub(crate) const COLOR_DESKTOP_BG: u32 = 0xFF1E1E1E;

// ── Menubar Colors ─────────────────────────────────────────────────────────

#[inline(always)]
pub(crate) fn color_menubar_bg() -> u32 {
    if is_light() {
        0xD9F7F9FF
    } else {
        0xCD11182B
    }
}

#[inline(always)]
pub(crate) fn color_menubar_border() -> u32 {
    if is_light() {
        0x4025334F
    } else {
        0x38FFFFFF
    }
}

#[inline(always)]
pub(crate) fn color_menubar_text() -> u32 {
    if is_light() {
        0xFF1D1D1F
    } else {
        0xFFF6F8FF
    }
}

// ── Title Bar Colors ───────────────────────────────────────────────────────

#[inline(always)]
pub(crate) fn color_titlebar_focused() -> u32 {
    if is_light() {
        0xFFE8E8E8
    } else {
        0xFF3C3C3C
    }
}

#[inline(always)]
pub(crate) fn color_titlebar_unfocused() -> u32 {
    if is_light() {
        0xFFF0F0F0
    } else {
        0xFF2A2A2A
    }
}

#[inline(always)]
pub(crate) fn color_titlebar_text() -> u32 {
    if is_light() {
        0xFF1D1D1F
    } else {
        0xFFE0E0E0
    }
}

// ── Title Bar Gradient (top → bottom for subtle depth) ────────────────────

#[inline(always)]
pub(crate) fn color_titlebar_focused_top() -> u32 {
    if is_light() {
        0xFFF1F1F3
    } else {
        0xFF3C3C40
    }
}

#[inline(always)]
pub(crate) fn color_titlebar_focused_bottom() -> u32 {
    if is_light() {
        0xFFEAEAED
    } else {
        0xFF36363A
    }
}

#[inline(always)]
pub(crate) fn color_titlebar_unfocused_top() -> u32 {
    if is_light() {
        0xFFF6F6F8
    } else {
        0xFF2C2C2F
    }
}

#[inline(always)]
pub(crate) fn color_titlebar_unfocused_bottom() -> u32 {
    if is_light() {
        0xFFF2F2F4
    } else {
        0xFF29292C
    }
}

// ── Window Colors ──────────────────────────────────────────────────────────

#[inline(always)]
pub(crate) fn color_window_bg() -> u32 {
    if is_light() {
        0xFFF5F5F7
    } else {
        0xFF1E1E1E
    }
}

#[inline(always)]
pub(crate) fn color_window_border() -> u32 {
    if is_light() {
        0xFFD8D8DC
    } else {
        0xFF454549
    }
}

#[inline(always)]
pub(crate) fn color_btn_unfocused() -> u32 {
    if is_light() {
        0xFFC7C7CC
    } else {
        0xFF5A5A5E
    }
}

// ── Traffic Light Buttons ──────────────────────────────────────────────────

pub(crate) const COLOR_CLOSE_BTN: u32 = 0xFFFF5F56;
pub(crate) const COLOR_MIN_BTN: u32 = 0xFFFEBD2E;
pub(crate) const COLOR_MAX_BTN: u32 = 0xFF27C93F;

pub(crate) const COLOR_CLOSE_HOVER: u32 = 0xFFFF7B73;
pub(crate) const COLOR_MIN_HOVER: u32 = 0xFFFECE56;
pub(crate) const COLOR_MAX_HOVER: u32 = 0xFF3DD654;
pub(crate) const COLOR_CLOSE_PRESS: u32 = 0xFFCC4C45;
pub(crate) const COLOR_MIN_PRESS: u32 = 0xFFCB9724;
pub(crate) const COLOR_MAX_PRESS: u32 = 0xFF1FA030;

// ── Notification Colors ───────────────────────────────────────────────

#[inline(always)]
pub(crate) fn color_notif_bg() -> u32 {
    if is_light() {
        0xF0F5F5F7
    } else {
        0xF02C2C2E
    }
}

#[inline(always)]
pub(crate) fn color_notif_title() -> u32 {
    if is_light() {
        0xFF1D1D1F
    } else {
        0xFFE6E6E6
    }
}

#[inline(always)]
pub(crate) fn color_notif_message() -> u32 {
    if is_light() {
        0xFF6E6E73
    } else {
        0xFF969696
    }
}

#[inline(always)]
pub(crate) fn color_notif_time() -> u32 {
    if is_light() {
        0xFF8E8E93
    } else {
        0xFF6A6A6E
    }
}

// ── Volume HUD Colors ─────────────────────────────────────────────────

#[inline(always)]
pub(crate) fn color_hud_bg() -> u32 {
    if is_light() {
        0xE6F0F0F5
    } else {
        0xE61C1C1E
    }
}

#[inline(always)]
pub(crate) fn color_hud_bar() -> u32 {
    if is_light() {
        0xFF007AFF
    } else {
        0xFF0A84FF
    }
}

#[inline(always)]
pub(crate) fn color_hud_bar_bg() -> u32 {
    if is_light() {
        0xFFD1D1D6
    } else {
        0xFF3A3A3C
    }
}

#[inline(always)]
pub(crate) fn color_hud_text() -> u32 {
    if is_light() {
        0xFF1D1D1F
    } else {
        0xFFE6E6E6
    }
}

// ── System Font ────────────────────────────────────────────────────────────

pub(crate) const FONT_ID: u16 = 0;
pub(crate) const FONT_ID_BOLD: u16 = 1;
pub(crate) const FONT_SIZE: u16 = 13;

/// Scaled system font size in physical pixels (DPI-scaled).
#[inline(always)]
pub(crate) fn scaled_font_size() -> u16 {
    scale_font(FONT_SIZE)
}

// ── Title Bar Layout ───────────────────────────────────────────────────────

/// Traffic-light button diameter in physical pixels (DPI-scaled).
#[inline(always)]
pub(crate) fn title_btn_size() -> u32 {
    scale(12)
}

/// Traffic-light button Y offset in physical pixels (DPI-scaled).
#[inline(always)]
pub(crate) fn title_btn_y() -> u32 {
    scale(8)
}

/// Spacing between traffic-light button centers in physical pixels (DPI-scaled).
#[inline(always)]
pub(crate) fn title_btn_spacing() -> u32 {
    scale(20)
}

// ── Button Animation Helpers ───────────────────────────────────────────────

/// Compute a unique animation ID for a window button.
/// Encodes window_id and button index (0=close, 1=min, 2=max) into one u32.
pub(crate) fn button_anim_id(window_id: u32, btn: u8) -> u32 {
    window_id.wrapping_mul(4).wrapping_add(btn as u32)
}

/// Look up hover target colour for a button index.
pub(crate) fn button_hover_color(btn: u8) -> u32 {
    match btn {
        0 => COLOR_CLOSE_HOVER,
        1 => COLOR_MIN_HOVER,
        _ => COLOR_MAX_HOVER,
    }
}

/// Look up press target colour for a button index.
pub(crate) fn button_press_color(btn: u8) -> u32 {
    match btn {
        0 => COLOR_CLOSE_PRESS,
        1 => COLOR_MIN_PRESS,
        _ => COLOR_MAX_PRESS,
    }
}
