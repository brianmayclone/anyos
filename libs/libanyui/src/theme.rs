//! Theme color palette and sizing constants.
//!
//! Colors are dynamic — they change based on the system theme (dark/light)
//! and are loaded from `/System/compositor/themes/{dark,light}.conf` at init
//! time.  Falls back to built-in defaults if the files are missing.
//!
//! The theme value is stored locally and set via `set_theme()`.

use alloc::vec::Vec;

// ── ThemeColors struct ──────────────────────────────────────────────────────

/// All semantic theme colors.
///
/// Each field is an ARGB `u32` (`0xAARRGGBB`).  Controls reference these
/// values on every `render()` so that theme switches take effect immediately.
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
pub struct ThemeColors {
    pub window_bg: u32,
    pub text: u32,
    pub text_secondary: u32,
    pub text_disabled: u32,
    pub accent: u32,
    pub accent_hover: u32,
    pub destructive: u32,
    pub success: u32,
    pub warning: u32,
    pub control_bg: u32,
    pub control_hover: u32,
    pub control_pressed: u32,
    pub input_bg: u32,
    pub input_border: u32,
    pub input_focus: u32,
    pub separator: u32,
    pub selection: u32,
    pub sidebar_bg: u32,
    pub card_bg: u32,
    pub card_border: u32,
    pub badge_red: u32,
    pub toggle_on: u32,
    pub toggle_off: u32,
    pub toggle_thumb: u32,
    pub scrollbar: u32,
    pub scrollbar_track: u32,
    pub check_mark: u32,
    // ── Extended fields (controls that previously hardcoded colors) ───
    pub toolbar_bg: u32,
    pub tab_inactive_bg: u32,
    pub tab_hover_bg: u32,
    pub tab_border_active: u32,
    pub editor_bg: u32,
    pub editor_line_hl: u32,
    pub editor_selection: u32,
    pub alt_row_bg: u32,
    pub placeholder_bg: u32,
}

// ── Built-in default palettes (overwritten by .conf at runtime) ─────────
// Programs without file access keep these, so they must equal the files in
// sysroot/System/compositor/themes. tests/anyui_controls.rs compares them.

static mut DARK: ThemeColors = ThemeColors {
    window_bg: 0xFF1E1E1E,
    text: 0xFFE6E6E6,
    text_secondary: 0xFF969696,
    text_disabled: 0xFF5A5A5A,
    accent: 0xFF007AFF,
    accent_hover: 0xFF0A84FF,
    destructive: 0xFFFF3B30,
    success: 0xFF30D158,
    warning: 0xFFFFD60A,
    control_bg: 0xFF3C3C3C,
    control_hover: 0xFF484848,
    control_pressed: 0xFF2A2A2A,
    input_bg: 0xFF1A1A1A,
    input_border: 0xFF505050,
    input_focus: 0xFF007AFF,
    separator: 0xFF3D3D3D,
    selection: 0xFF0A54C4,
    sidebar_bg: 0xFF252525,
    card_bg: 0xFF2A2A2A,
    card_border: 0xFF3A3A3A,
    badge_red: 0xFFFF3B30,
    toggle_on: 0xFF30D158,
    toggle_off: 0xFF636366,
    toggle_thumb: 0xFFFFFFFF,
    scrollbar: 0xFF6C6C70,
    scrollbar_track: 0xFF3A3A3C,
    check_mark: 0xFFFFFFFF,
    toolbar_bg: 0xFF2C2C2E,
    tab_inactive_bg: 0xFF2D2D2D,
    tab_hover_bg: 0xFF383838,
    tab_border_active: 0xFF007ACC,
    editor_bg: 0xFF1E1E1E,
    editor_line_hl: 0xFF2A2D2E,
    editor_selection: 0xFF264F78,
    alt_row_bg: 0xFF232323,
    placeholder_bg: 0xFF2A2A2A,
};

static mut LIGHT: ThemeColors = ThemeColors {
    window_bg: 0xFFF5F5F7,
    text: 0xFF1D1D1F,
    text_secondary: 0xFF86868B,
    text_disabled: 0xFFC7C7CC,
    accent: 0xFF007AFF,
    accent_hover: 0xFF0A84FF,
    destructive: 0xFFFF3B30,
    success: 0xFF34C759,
    warning: 0xFFFF9F0A,
    control_bg: 0xFFE5E5EA,
    control_hover: 0xFFD1D1D6,
    control_pressed: 0xFFC7C7CC,
    input_bg: 0xFFFFFFFF,
    input_border: 0xFFC7C7CC,
    input_focus: 0xFF007AFF,
    separator: 0xFFC6C6C8,
    selection: 0xFF007AFF,
    sidebar_bg: 0xFFF2F2F7,
    card_bg: 0xFFFFFFFF,
    card_border: 0xFFD1D1D6,
    badge_red: 0xFFFF3B30,
    toggle_on: 0xFF34C759,
    toggle_off: 0xFFC7C7CC,
    toggle_thumb: 0xFFFFFFFF,
    scrollbar: 0xFFB4B4B9,
    scrollbar_track: 0xFFE5E5EA,
    check_mark: 0xFFFFFFFF,
    toolbar_bg: 0xFFE8E8ED,
    tab_inactive_bg: 0xFFE0E0E0,
    tab_hover_bg: 0xFFD0D0D0,
    tab_border_active: 0xFF007ACC,
    editor_bg: 0xFFF5F5F7,
    editor_line_hl: 0xFFE8E8EC,
    editor_selection: 0xFFBBDEFB,
    alt_row_bg: 0xFFF0F0F2,
    placeholder_bg: 0xFFE0E0E0,
};

// ── Theme flag and accessors ────────────────────────────────────────────────

/// Address of the theme flag in the shared uisys DLIB export page.
///
/// The compositor writes here via `dll::set_dll_u32()`. All apps read the
/// same page (mapped RO), so theme changes propagate system-wide.
#[cfg(not(test))]
const THEME_SHARED_ADDR: *const u32 = 0x0400_000C as *const u32;
#[cfg(test)]
const THEME_SHARED_ADDR: *const u32 = core::ptr::addr_of!(CURRENT_THEME_LOCAL);

/// Fallback for when the shared page isn't mapped yet (e.g. during init).
static mut CURRENT_THEME_LOCAL: u32 = 0;

/// Set the local theme fallback (used before shared page is available).
pub fn set_theme(light: bool) {
    unsafe {
        CURRENT_THEME_LOCAL = if light { 1 } else { 0 };
    }
}

/// Get the current theme flag (0 = dark, 1 = light).
///
/// Reads from the shared uisys DLIB page so all processes stay in sync.
pub fn get_theme() -> u32 {
    unsafe { core::ptr::read_volatile(THEME_SHARED_ADDR) }
}

/// Get the current theme colors.
///
/// Reads the theme flag from the shared page, so all apps always use the
/// correct palette regardless of which process changed the theme.
#[inline(always)]
pub fn colors() -> &'static ThemeColors {
    unsafe {
        if is_light() {
            &*core::ptr::addr_of!(LIGHT)
        } else {
            &*core::ptr::addr_of!(DARK)
        }
    }
}

/// Appearance of the subtree that is being drawn: 0 follows the desktop,
/// 1 is dark, 2 is light.
static SCHEME: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// Draw with the appearance of one control and everything on it.
/// 0 keeps the appearance of the surroundings.
pub fn with_scheme<R>(scheme: u8, draw: impl FnOnce() -> R) -> R {
    use core::sync::atomic::Ordering::Relaxed;
    if scheme == 0 {
        return draw();
    }
    let outer = SCHEME.swap(scheme, Relaxed);
    let result = draw();
    SCHEME.store(outer, Relaxed);
    result
}

/// Check if the current theme is light.
#[inline(always)]
pub fn is_light() -> bool {
    match SCHEME.load(core::sync::atomic::Ordering::Relaxed) {
        0 => unsafe { core::ptr::read_volatile(THEME_SHARED_ADDR) != 0 },
        scheme => scheme == 2,
    }
}

/// Return a raw pointer to the current theme palette.
///
/// Used by the client library so it can read the live palette without
/// duplicating the color data.
pub fn colors_ptr() -> *const ThemeColors {
    colors() as *const ThemeColors
}

// ── .conf file loading ──────────────────────────────────────────────────────

/// Paths for on-disk theme definitions.
const DARK_CONF_PATH: &str = "/System/compositor/themes/dark.conf";
const LIGHT_CONF_PATH: &str = "/System/compositor/themes/light.conf";

/// Path for the user's current accent style preference.
const CURRENT_STYLE_PATH: &str = "/System/compositor/themes/current_style";
/// Directory containing accent style `.conf` files.
const STYLE_DIR: &str = "/System/compositor/themes/style/";

/// Load theme palettes from disk.  Missing or malformed files are silently
/// ignored — the built-in defaults remain in effect for any keys not found.
///
/// Also loads the current accent style preference if set.
pub fn load_from_disk() {
    if let Some(data) = read_file(DARK_CONF_PATH) {
        parse_conf_into(&data, core::ptr::addr_of_mut!(DARK));
    }
    if let Some(data) = read_file(LIGHT_CONF_PATH) {
        parse_conf_into(&data, core::ptr::addr_of_mut!(LIGHT));
    }
    load_current_style();
}

/// Use the signed-in user's preference, with a fallback for older desktops.
fn load_current_style() {
    #[cfg(target_os = "none")]
    let preferred = libconf_schema::profile("libanyui").read_string("accent");
    #[cfg(not(target_os = "none"))]
    let preferred: Option<alloc::string::String> = None;
    let data = preferred
        .map(|s| s.into_bytes())
        .or_else(|| read_file(CURRENT_STYLE_PATH));
    let Some(data) = data else {
        return;
    };
    let Ok(name) = core::str::from_utf8(&data) else {
        return;
    };
    let name = name.trim();
    if name.is_empty() || name.contains(['/', '\\']) {
        return;
    }

    let mut path_buf = [0u8; 128];
    let prefix = STYLE_DIR.as_bytes();
    let suffix = b".conf";
    let total = prefix.len() + name.len() + suffix.len();
    if total > path_buf.len() {
        return;
    }

    path_buf[..prefix.len()].copy_from_slice(prefix);
    path_buf[prefix.len()..prefix.len() + name.len()].copy_from_slice(name.as_bytes());
    path_buf[prefix.len() + name.len()..total].copy_from_slice(suffix);

    let path = match core::str::from_utf8(&path_buf[..total]) {
        Ok(s) => s,
        Err(_) => return,
    };

    let Some(style_data) = read_file(path) else {
        return;
    };
    if let Some((da, dh, la, lh)) = parse_style_conf(&style_data) {
        apply_accent_style(da, dh, la, lh);
    }
}

/// Parse an accent style `.conf` file.
///
/// Returns `(dark_accent, dark_hover, light_accent, light_hover)`.
pub fn parse_style_conf(data: &[u8]) -> Option<(u32, u32, u32, u32)> {
    let text = core::str::from_utf8(data).ok()?;
    let mut da = None;
    let mut dh = None;
    let mut la = None;
    let mut lh = None;

    for line in text.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(eq) = line.find('=') else { continue };
        let key = line[..eq].trim();
        let val_str = line[eq + 1..].trim();
        let Some(val) = parse_hex_color(val_str) else {
            continue;
        };

        match key {
            "ACCENT_DARK" => da = Some(val),
            "ACCENT_HOVER_DARK" => dh = Some(val),
            "ACCENT_LIGHT" => la = Some(val),
            "ACCENT_HOVER_LIGHT" => lh = Some(val),
            _ => {}
        }
    }

    Some((da?, dh?, la?, lh?))
}

/// Apply accent style overrides to **both** palettes.
///
/// `dark_accent`/`dark_hover` override DARK, `light_accent`/`light_hover` override LIGHT.
pub fn apply_accent_style(dark_accent: u32, dark_hover: u32, light_accent: u32, light_hover: u32) {
    unsafe {
        let dark = core::ptr::addr_of_mut!(DARK);
        (*dark).accent = dark_accent;
        (*dark).accent_hover = dark_hover;
        (*dark).input_focus = dark_accent;
        let light = core::ptr::addr_of_mut!(LIGHT);
        (*light).accent = light_accent;
        (*light).accent_hover = light_hover;
        (*light).input_focus = light_accent;
    }
}

/// Read a small file into a `Vec<u8>`.  Returns `None` on failure.
fn read_file(path: &str) -> Option<Vec<u8>> {
    use crate::syscall;
    let fd = syscall::open(path, 0);
    if fd == u32::MAX {
        return None;
    }
    // Theme files should be well under 4 KiB.
    let mut buf = alloc::vec![0u8; 4096];
    let n = syscall::read(fd, &mut buf);
    syscall::close(fd);
    if n == 0 || n == u32::MAX {
        return None;
    }
    buf.truncate(n as usize);
    Some(buf)
}

/// Parse `KEY=0xAARRGGBB` lines into a `ThemeColors` struct.
fn parse_conf_into(data: &[u8], tc: *mut ThemeColors) {
    let text = match core::str::from_utf8(data) {
        Ok(s) => s,
        Err(_) => return,
    };

    for line in text.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(eq) = line.find('=') else { continue };
        let key = line[..eq].trim();
        let val_str = line[eq + 1..].trim();
        let Some(val) = parse_hex_color(val_str) else {
            continue;
        };

        unsafe {
            match key {
                "WINDOW_BG" => (*tc).window_bg = val,
                "TEXT" => (*tc).text = val,
                "TEXT_SECONDARY" => (*tc).text_secondary = val,
                "TEXT_DISABLED" => (*tc).text_disabled = val,
                "ACCENT" => (*tc).accent = val,
                "ACCENT_HOVER" => (*tc).accent_hover = val,
                "DESTRUCTIVE" => (*tc).destructive = val,
                "SUCCESS" => (*tc).success = val,
                "WARNING" => (*tc).warning = val,
                "CONTROL_BG" => (*tc).control_bg = val,
                "CONTROL_HOVER" => (*tc).control_hover = val,
                "CONTROL_PRESSED" => (*tc).control_pressed = val,
                "INPUT_BG" => (*tc).input_bg = val,
                "INPUT_BORDER" => (*tc).input_border = val,
                "INPUT_FOCUS" => (*tc).input_focus = val,
                "SEPARATOR" => (*tc).separator = val,
                "SELECTION" => (*tc).selection = val,
                "SIDEBAR_BG" => (*tc).sidebar_bg = val,
                "CARD_BG" => (*tc).card_bg = val,
                "CARD_BORDER" => (*tc).card_border = val,
                "BADGE_RED" => (*tc).badge_red = val,
                "TOGGLE_ON" => (*tc).toggle_on = val,
                "TOGGLE_OFF" => (*tc).toggle_off = val,
                "TOGGLE_THUMB" => (*tc).toggle_thumb = val,
                "SCROLLBAR" => (*tc).scrollbar = val,
                "SCROLLBAR_TRACK" => (*tc).scrollbar_track = val,
                "CHECK_MARK" => (*tc).check_mark = val,
                "TOOLBAR_BG" => (*tc).toolbar_bg = val,
                "TAB_INACTIVE_BG" => (*tc).tab_inactive_bg = val,
                "TAB_HOVER_BG" => (*tc).tab_hover_bg = val,
                "TAB_BORDER_ACTIVE" => (*tc).tab_border_active = val,
                "EDITOR_BG" => (*tc).editor_bg = val,
                "EDITOR_LINE_HL" => (*tc).editor_line_hl = val,
                "EDITOR_SELECTION" => (*tc).editor_selection = val,
                "ALT_ROW_BG" => (*tc).alt_row_bg = val,
                "PLACEHOLDER_BG" => (*tc).placeholder_bg = val,
                _ => {} // unknown key — silently skip
            }
        }
    }
}

/// Parse a `0xAARRGGBB` hex string into a `u32`.
fn parse_hex_color(s: &str) -> Option<u32> {
    let hex = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))?;
    if hex.len() != 8 {
        return None;
    }
    let mut val: u32 = 0;
    for &b in hex.as_bytes() {
        let digit = match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => return None,
        };
        val = (val << 4) | digit as u32;
    }
    Some(val)
}

// ── Color utility functions (zero-cost color math) ───────────────────

/// Darken a color by subtracting `amount` from each RGB channel.
#[inline(always)]
pub fn darken(color: u32, amount: u32) -> u32 {
    let a = color & 0xFF000000;
    let r = ((color >> 16) & 0xFF).saturating_sub(amount);
    let g = ((color >> 8) & 0xFF).saturating_sub(amount);
    let b = (color & 0xFF).saturating_sub(amount);
    a | (r << 16) | (g << 8) | b
}

/// Lighten a color by adding `amount` to each RGB channel.
#[inline(always)]
pub fn lighten(color: u32, amount: u32) -> u32 {
    let a = color & 0xFF000000;
    let r = (((color >> 16) & 0xFF) + amount).min(255);
    let g = (((color >> 8) & 0xFF) + amount).min(255);
    let b = ((color & 0xFF) + amount).min(255);
    a | (r << 16) | (g << 8) | b
}

/// Set the alpha channel of a color (0 = transparent, 255 = opaque).
#[inline(always)]
pub fn with_alpha(color: u32, alpha: u32) -> u32 {
    (color & 0x00FFFFFF) | ((alpha & 0xFF) << 24)
}

// ── Theme changes ─────────────────────────────────────────────────────

/// What a stored colour is used for. The same value can mean different things.
#[derive(Clone, Copy, PartialEq)]
pub enum ColorUse {
    Text,
    Fill,
}

/// Palette entries a text or symbol can use, most likely ones first.
fn text_entries(c: &ThemeColors) -> [u32; 8] {
    [c.text, c.text_secondary, c.text_disabled, c.accent, c.accent_hover, c.destructive, c.success, c.warning]
}

/// Palette entries a surface can use, most likely ones first.
fn fill_entries(c: &ThemeColors) -> [u32; 34] {
    [
        c.window_bg,
        c.card_bg,
        c.sidebar_bg,
        c.toolbar_bg,
        c.control_bg,
        c.control_hover,
        c.control_pressed,
        c.input_bg,
        c.input_border,
        c.input_focus,
        c.separator,
        c.selection,
        c.card_border,
        c.badge_red,
        c.toggle_on,
        c.toggle_off,
        c.scrollbar,
        c.scrollbar_track,
        c.tab_inactive_bg,
        c.tab_hover_bg,
        c.tab_border_active,
        c.editor_bg,
        c.editor_line_hl,
        c.editor_selection,
        c.alt_row_bg,
        c.placeholder_bg,
        c.accent,
        c.accent_hover,
        c.destructive,
        c.success,
        c.warning,
        c.text,
        c.text_secondary,
        c.text_disabled,
    ]
}

/// The step from one palette to another. Programs pass palette values to
/// controls as plain colours; this finds them again after a theme change.
pub struct PaletteChange {
    pub old: ThemeColors,
    pub new: ThemeColors,
}

impl PaletteChange {
    /// Translate a colour of the old palette. Own colours of a program stay.
    /// `slot` remembers the entry, because two entries may share one value.
    pub fn map(&self, color: u32, usage: ColorUse, slot: &mut u8) -> u32 {
        if color >> 24 == 0 {
            return color;
        }
        let rgb = color & 0x00FF_FFFF;
        let pick = |old: &[u32], new: &[u32], slot: &mut u8| {
            let same = |i: &usize| old.get(*i).is_some_and(|v| v & 0x00FF_FFFF == rgb);
            let index = (*slot as usize)
                .checked_sub(1)
                .filter(same)
                .or_else(|| (0..old.len()).find(same));
            match index {
                Some(i) => {
                    *slot = i as u8 + 1;
                    (color & 0xFF00_0000) | (new[i] & 0x00FF_FFFF)
                }
                None => {
                    *slot = 0;
                    color
                }
            }
        };
        match usage {
            ColorUse::Text => pick(&text_entries(&self.old), &text_entries(&self.new), slot),
            ColorUse::Fill => pick(&fill_entries(&self.old), &fill_entries(&self.new), slot),
        }
    }

    pub fn text(&self, color: u32) -> u32 {
        self.map(color, ColorUse::Text, &mut 0)
    }

    pub fn fill(&self, color: u32) -> u32 {
        self.map(color, ColorUse::Fill, &mut 0)
    }

    /// Recolour a symbol or shape drawn in one single palette colour. Pictures stay.
    pub fn symbol(&self, pixels: &mut [u32]) {
        let Some(first) = pixels.iter().find(|p| **p >> 24 != 0).copied() else {
            return;
        };
        let rgb = first & 0x00FF_FFFF;
        if pixels.iter().any(|p| p >> 24 != 0 && p & 0x00FF_FFFF != rgb) {
            return;
        }
        // Symbols use text colours, rounded backgrounds use surface colours.
        let solid = first | 0xFF00_0000;
        let new = match self.text(solid) {
            same if same == solid => self.fill(solid),
            new => new,
        } & 0x00FF_FFFF;
        if new != rgb {
            for p in pixels.iter_mut().filter(|p| **p >> 24 != 0) {
                *p = (*p & 0xFF00_0000) | new;
            }
        }
    }
}

/// Palette the stored colours of all controls belong to.
static mut APPLIED: Option<ThemeColors> = None;

/// Take the change since the last call, if the palette differs.
pub fn take_change() -> Option<PaletteChange> {
    let new = *colors();
    let old = unsafe { (*core::ptr::addr_of_mut!(APPLIED)).replace(new) }?;
    (old != new).then_some(PaletteChange { old, new })
}

// ── DPI Scale Factor ──────────────────────────────────────────────────

/// Address of the `scale` field in the uisys.dlib shared page (offset 0x14).
const UISYS_SCALE_ADDR: *const u32 = 0x0400_0014 as *const u32;

/// Cached scale factor — refreshed once per frame via `refresh_scale_cache()`.
static mut CACHED_SCALE: u32 = 100;

// Tests run side by side, each with its own scale.
#[cfg(test)]
std::thread_local! {
    static TEST_SCALE: core::cell::Cell<u32> = const { core::cell::Cell::new(100) };
}

#[cfg(test)]
pub unsafe fn test_scale(percent: u32) {
    TEST_SCALE.set(percent);
}

/// Refresh the cached scale factor from the shared DLIB page.
/// Called once per event-loop iteration to avoid repeated volatile reads.
pub fn refresh_scale_cache() {
    unsafe {
        let v = core::ptr::read_volatile(UISYS_SCALE_ADDR);
        CACHED_SCALE = if v >= 100 && v <= 300 { v } else { 100 };
    }
}

/// Runs `f` in another scale, for pages that are not shown on the screen.
pub(crate) fn with_scale<R>(percent: u32, f: impl FnOnce() -> R) -> R {
    let shown = scale_factor();
    #[cfg(test)]
    TEST_SCALE.set(percent);
    #[cfg(not(test))]
    unsafe { CACHED_SCALE = percent };
    let result = f();
    #[cfg(test)]
    TEST_SCALE.set(shown);
    #[cfg(not(test))]
    unsafe { CACHED_SCALE = shown };
    result
}

/// Current DPI scale factor as percentage (100 = 1x, 200 = 2x, etc.).
#[inline(always)]
pub fn scale_factor() -> u32 {
    #[cfg(test)]
    return TEST_SCALE.get();
    #[cfg(not(test))]
    unsafe { CACHED_SCALE }
}

/// Scale a u32 pixel value by the current DPI factor (with rounding).
#[inline(always)]
pub fn scale(val: u32) -> u32 {
    crate::dpi::scale_size(val, scale_factor())
}

/// Scale an i32 pixel value by the current DPI factor (with rounding).
#[inline(always)]
pub fn scale_i32(val: i32) -> i32 {
    crate::dpi::edge(val, scale_factor())
}

/// Reverse-scale a physical pixel value to logical pixels.
#[inline(always)]
pub fn unscale(val: i32) -> i32 {
    crate::dpi::logical_edge(val, scale_factor())
}

#[inline(always)]
pub fn unscale_pointer(pixel: i32) -> i32 {
    crate::dpi::pixel(pixel, scale_factor())
}

/// Reverse-scale a physical u32 value to logical pixels.
#[inline(always)]
pub fn unscale_u32(val: u32) -> u32 {
    crate::dpi::logical_size(val, scale_factor())
}

// ── Sizing constants (theme-independent, DPI-scaled) ──────────────

/// Logical base values for sizing constants. These are the values at 100%.
/// All public accessors return DPI-scaled values.

#[inline(always)]
pub fn button_height() -> u32 {
    scale(28)
}
#[inline(always)]
pub fn button_padding_h() -> u32 {
    scale(16)
}
#[inline(always)]
pub fn button_corner() -> u32 {
    scale(7)
}
#[inline(always)]
pub fn input_height() -> u32 {
    scale(28)
}
#[inline(always)]
pub fn input_corner() -> u32 {
    scale(12)
}
#[inline(always)]
pub fn toggle_width() -> u32 {
    scale(36)
}
#[inline(always)]
pub fn toggle_height() -> u32 {
    scale(20)
}
#[inline(always)]
pub fn toggle_thumb_size() -> u32 {
    scale(16)
}
#[inline(always)]
pub fn checkbox_size() -> u32 {
    scale(18)
}
#[inline(always)]
pub fn radio_size() -> u32 {
    scale(18)
}
#[inline(always)]
pub fn card_corner() -> u32 {
    scale(10)
}
#[inline(always)]
pub fn tooltip_corner() -> u32 {
    scale(6)
}
#[inline(always)]
pub fn alert_corner() -> u32 {
    scale(10)
}

/// Logical font size constants (NOT scaled — scaling happens at render time
/// via `draw::scale_font()` when passing to libfont).
pub const FONT_SIZE_SMALL: u16 = 13;
pub const FONT_SIZE_DEFAULT: u16 = 13;
pub const FONT_SIZE_NORMAL: u16 = 16;
pub const FONT_SIZE_LARGE: u16 = 20;
pub const FONT_SIZE_TITLE: u16 = 24;

/// Shadow spread for floating elements (Alert, Tooltip, ContextMenu).
/// DPI-scaled to maintain proportional appearance.
#[inline(always)]
pub fn popup_shadow_spread() -> i32 {
    scale_i32(8)
}
/// Shadow alpha for floating elements (constant — alpha does not scale).
pub const POPUP_SHADOW_ALPHA: u32 = 50;
/// Shadow Y-offset for floating elements (light comes from above).
#[inline(always)]
pub fn popup_shadow_offset_y() -> i32 {
    scale_i32(2)
}
