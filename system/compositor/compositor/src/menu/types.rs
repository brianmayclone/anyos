//! Menu data structures, constants, and SHM binary format parsing.

use alloc::string::String;
use alloc::vec::Vec;

// ── Theme Constants ──────────────────────────────────────────────────────────

pub(crate) const FONT_ID: u16 = 0;
pub(crate) const FONT_ID_BOLD: u16 = 1;

/// Menubar height in physical pixels (DPI-scaled).
/// Delegates to the canonical definition in `window::menubar_height()`.
#[inline(always)]
pub(crate) fn menubar_height() -> u32 {
    crate::desktop::window::menubar_height()
}

/// Keep drawing, pointer targets and partial clock invalidation in device pixels.
pub(crate) fn clock_width() -> u32 {
    crate::desktop::theme::scale(60)
}

pub(crate) fn status_icon_size() -> i32 {
    crate::desktop::theme::scale(16) as i32
}

/// Menu bar text color — theme-aware (dark text on light, light text on dark).
#[inline(always)]
pub(crate) fn color_menubar_text() -> u32 {
    if crate::desktop::theme::is_light() {
        0xFF1D1D1F
    } else {
        0xFFE0E0E0
    }
}

/// Highlight overlay for the currently-open menu title.
#[inline(always)]
pub(crate) fn color_menubar_highlight() -> u32 {
    if crate::desktop::theme::is_light() {
        0x30000000
    } else {
        0x40FFFFFF
    }
}

/// Dropdown layers have no backdrop blur. Keep text underneath from showing through.
#[inline(always)]
pub(crate) fn color_dropdown_bg() -> u32 {
    if crate::desktop::theme::is_light() {
        0xFFF0F0F5
    } else {
        0xFF303035
    }
}

/// Dropdown 1px border.
#[inline(always)]
pub(crate) fn color_dropdown_border() -> u32 {
    if crate::desktop::theme::is_light() {
        0xFFD1D1D6
    } else {
        0xFF505055
    }
}

pub(crate) const COLOR_HOVER_BG: u32 = 0xFF0866DA;

/// Separator line inside dropdown menus.
#[inline(always)]
pub(crate) fn color_separator() -> u32 {
    if crate::desktop::theme::is_light() {
        0xFFD1D1D6
    } else {
        0xFF505055
    }
}

/// Disabled (grayed-out) menu item text — theme-aware.
#[inline(always)]
pub(crate) fn color_disabled_text() -> u32 {
    if crate::desktop::theme::is_light() {
        0xFF72727A
    } else {
        0xFF939398
    }
}

pub(crate) const COLOR_CHECK: u32 = 0xFF0A84FF;

pub(crate) const SYSTEM_MENU_INDEX: usize = usize::MAX;

// ── Menu Item Flags ──────────────────────────────────────────────────────────

pub const MENU_FLAG_DISABLED: u32 = 0x01;
pub const MENU_FLAG_SEPARATOR: u32 = 0x02;
pub const MENU_FLAG_CHECKED: u32 = 0x04;
/// The items after this one with a greater depth (bits 8 to 11) are its submenu.
pub const MENU_FLAG_SUBMENU: u32 = 0x08;
/// On the first item of the first menu: it is the menu of the program, with
/// its own commands to hide and to quit.
pub(super) const MENU_FLAG_PROGRAM: u32 = 0x10;
/// What a program may change later. The rest is the structure of the menu.
pub(super) const MENU_FLAGS_STATE: u32 = MENU_FLAG_DISABLED | MENU_FLAG_CHECKED;

/// Largest description of a menu bar, in bytes.
pub use libdesktop::menu_icons::MENU_BYTES;

// ── Well-known App Menu Item IDs ─────────────────────────────────────────────

/// "About <App>" menu item ID (auto-generated app menu).
pub const APP_MENU_ABOUT: u32 = 0xFFF0;
/// "Hide <App>" menu item ID (auto-generated app menu).
pub const APP_MENU_HIDE: u32 = 0xFFF1;
/// "Quit <App>" menu item ID (auto-generated app menu).
pub const APP_MENU_QUIT: u32 = 0xFFF2;

// ── System Menu Item IDs ────────────────────────────────────────────────────

pub const SYS_MENU_ABOUT: u32 = 0xFFE0;
pub const SYS_MENU_SETTINGS: u32 = 0xFFE1;
pub const SYS_MENU_LOGOUT: u32 = 0xFFE2;
pub const SYS_MENU_SLEEP: u32 = 0xFFE3;
pub const SYS_MENU_LOCK: u32 = 0xFFD9;
pub const SYS_MENU_RESTART: u32 = 0xFFE4;
pub const SYS_MENU_SHUTDOWN: u32 = 0xFFE5;
pub const SYS_MENU_TILE_WINDOWS: u32 = 0xFFE6;
pub const SYS_MENU_NOTIFICATIONS: u32 = 0xFFE7;

// ── Data Structures ──────────────────────────────────────────────────────────

pub struct MenuItem {
    pub item_id: u32,
    pub flags: u32,
    /// Text, and after a tab the keys that do the same.
    pub label: String,
}

impl MenuItem {
    pub fn text(&self) -> &str {
        libdesktop::menu_icons::split(self.caption()).1
    }

    pub(crate) fn caption(&self) -> &str {
        self.label.split('\t').next().unwrap_or("")
    }

    pub(crate) fn icon_caption(&self) -> &str {
        if self.is_separator() || self.is_checked() || self.is_submenu() {
            ""
        } else {
            self.caption()
        }
    }

    pub fn keys(&self) -> Option<&str> {
        self.label.split_once('\t').map(|(_, keys)| keys)
    }

    pub(super) fn height(&self) -> u32 {
        crate::desktop::theme::scale(if self.is_separator() { 9 } else { 26 })
    }

    pub fn is_disabled(&self) -> bool {
        self.flags & MENU_FLAG_DISABLED != 0
    }
    pub fn is_separator(&self) -> bool {
        self.flags & MENU_FLAG_SEPARATOR != 0
    }
    pub fn is_submenu(&self) -> bool {
        self.flags & MENU_FLAG_SUBMENU != 0
    }
    pub fn is_checked(&self) -> bool {
        self.flags & MENU_FLAG_CHECKED != 0
    }
}

pub struct Menu {
    pub title: String,
    /// Alt and the first letter of the title open the menu. The program asks
    /// for it with a tab after the title.
    pub by_letter: bool,
    pub items: Vec<MenuItem>,
}

pub struct MenuBarDef {
    pub menus: Vec<Menu>,
    /// The first menu shows the window title because the program is unknown.
    pub follows_title: bool,
    /// The first menu has the name of the program in the language of the user.
    pub names_program: bool,
    /// Items added by the desktop, with their untranslated texts.
    pub supplied: Vec<(u32, &'static str)>,
}

impl Menu {
    pub fn letter(&self) -> Option<char> {
        self.title.chars().next().filter(|c| self.by_letter && c.is_alphabetic())
    }
}

impl MenuBarDef {
    /// The menu that Alt and this character open.
    pub fn menu_of_letter(&self, typed: char) -> Option<usize> {
        self.menus.iter().position(|menu| {
            menu.letter().is_some_and(|c| c.to_lowercase().eq(typed.to_lowercase()))
        })
    }

    pub fn new(menus: Vec<Menu>) -> Self {
        MenuBarDef { menus, follows_title: false, names_program: false, supplied: Vec::new() }
    }
}

pub(crate) struct MenuTitleLayout {
    pub(crate) caption: String,
    pub(crate) text_width: u32,
    pub(crate) x: i32,
    pub(crate) width: u32,
    pub(crate) menu_idx: usize,
}

pub struct OpenDropdown {
    pub menu_idx: usize,
    pub owner_window_id: u32,
    pub layer_id: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// Index into the items of the menu, as in `rows`.
    pub hover_idx: Option<usize>,
    /// The items of this level, and their top edges in the unscrolled content.
    pub(crate) rows: Vec<usize>,
    /// White masks aligned with rows. Recolour on hover without reading the pack again.
    pub(crate) icons: Vec<Option<alloc::rc::Rc<[u32]>>>,
    /// Only captions wider than the screen need a separate display string.
    pub(crate) shortened: alloc::collections::BTreeMap<usize, String>,
    pub(crate) items_y: Vec<i32>,
    /// Item that opened this submenu.
    pub(crate) opener: Option<usize>,
    /// Hidden part above, if the content is taller than the screen.
    pub(crate) scroll: i32,
    pub(crate) content: i32,
}

pub struct StatusIcon {
    pub owner_tid: u32,
    pub icon_id: u32,
    pub pixels: Vec<u32>,
    /// Pixels per side: 16, or more for icons that stay sharp when scaled.
    pub side: u32,
    pub(super) scaled: Vec<u32>,
}

impl StatusIcon {
    /// Retain the source across DPI changes and reuse the scaled raster on
    /// unrelated menu redraws.
    /// Color for an icon of one dark or light tone that would vanish in the
    /// menu bar. Programs draw such icons for the bar of another desktop.
    pub(super) fn ink(&self) -> Option<u32> {
        let luma = |p: u32| ((p >> 16 & 255) * 3 + (p >> 8 & 255) * 6 + (p & 255)) / 10;
        let (mut low, mut high, mut opaque) = (255, 0, 0);
        for &p in self.scaled.iter().filter(|&&p| p >> 24 > 64) {
            let (r, g, b) = (p >> 16 & 255, p >> 8 & 255, p & 255);
            if r.max(g).max(b) - r.min(g).min(b) > 24 {
                return None;
            }
            low = low.min(luma(p));
            high = high.max(luma(p));
            opaque += 1;
        }
        let bar = luma(crate::desktop::theme::color_menubar_bg());
        // A filled square is a picture, not a symbol.
        let symbol = opaque != 0 && opaque < self.scaled.len() && high - low <= 48;
        (symbol && low.abs_diff(bar) < 80 && high.abs_diff(bar) < 80)
            .then(|| crate::desktop::theme::color_menubar_text() & 0xFF_FFFF)
    }

    pub(super) fn refresh_raster(&mut self) {
        let slot = status_icon_size() as u32;
        if self.scaled.len() == (slot * slot) as usize {
            return;
        }
        self.scaled = alloc::vec![0; (slot * slot) as usize];
        let (x, y, w, h) = super::layout::artwork(&self.pixels, self.side);
        let (dw, dh) = super::layout::fit_artwork(w, h, slot);
        if dw == 0 {
            return;
        }
        let raster = if w >= dw && h >= dh {
            super::layout::shrink(&self.pixels, self.side, (x, y, w, h), (dw, dh))
        } else {
            let mut raster = alloc::vec![0; (dw * dh) as usize];
            if !libimage_client::trim_and_scale(&self.pixels, self.side, self.side, &mut raster, dw, dh) {
                return;
            }
            raster
        };
        let (left, top) = ((slot - dw) / 2, (slot - dh) / 2);
        for (row, line) in raster.chunks_exact(dw as usize).enumerate() {
            let to = ((row as u32 + top) * slot + left) as usize;
            self.scaled[to..to + line.len()].copy_from_slice(line);
        }
    }
}

pub enum MenuBarHit {
    None,
    SystemMenu,
    MenuTitle { menu_idx: usize },
    StatusIcon { owner_tid: u32, icon_id: u32 },
}

// ── SHM Binary Format Parsing ────────────────────────────────────────────────

const MENU_MAGIC: u32 = 0x4D454E55; // 'MENU'

impl MenuBarDef {
    /// Separate a one-shot keyboard request from the menu definition.
    /// Check the index against the transmitted titles before adding the app menu.
    pub(crate) fn parse_request(data: &[u8]) -> Option<(Self, Option<u32>)> {
        if !data.starts_with(b"MKEY") {
            return Some((Self::parse(data)?, None));
        }
        let menu = Self::parse(data.get(8..)?)?;
        let index = read_u32(data, 4);
        if index != u32::MAX && index as usize >= menu.menus.len() {
            return None;
        }
        Some((menu, Some(index)))
    }

    /// Parse a menu bar definition from raw SHM bytes.
    pub fn parse(data: &[u8]) -> Option<Self> {
        if data.len() < 8 {
            return None;
        }

        let magic = read_u32(data, 0);
        if magic != MENU_MAGIC {
            return None;
        }

        let num_menus = read_u32(data, 4) as usize;
        if num_menus > 32 {
            return None;
        }

        let mut offset = 8usize;
        let mut menus = Vec::with_capacity(num_menus);

        for _ in 0..num_menus {
            if offset + 4 > data.len() {
                return None;
            }
            let title_len = read_u32(data, offset) as usize;
            offset += 4;
            if offset + title_len > data.len() || title_len > 256 {
                return None;
            }
            let title = core::str::from_utf8(&data[offset..offset + title_len]).ok()?;
            offset += title_len;
            offset = align4(offset);

            if offset + 4 > data.len() {
                return None;
            }
            let num_items = read_u32(data, offset) as usize;
            offset += 4;
            if num_items > 512 {
                return None;
            }

            let mut items = Vec::with_capacity(num_items);
            for _ in 0..num_items {
                if offset + 12 > data.len() {
                    return None;
                }
                let item_id = read_u32(data, offset);
                let flags = read_u32(data, offset + 4);
                let label_len = read_u32(data, offset + 8) as usize;
                offset += 12;
                if offset + label_len > data.len() || label_len > 512 {
                    return None;
                }
                let label = core::str::from_utf8(&data[offset..offset + label_len]).ok()?;
                offset += label_len;
                offset = align4(offset);

                items.push(MenuItem {
                    item_id,
                    flags,
                    label: String::from(label),
                });
            }

            menus.push(Menu {
                title: String::from(title.trim_end_matches('\t')),
                by_letter: title.ends_with('\t'),
                items,
            });
        }

        Some(MenuBarDef::new(menus))
    }
}

fn read_u32(data: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

fn align4(n: usize) -> usize {
    (n + 3) & !3
}
