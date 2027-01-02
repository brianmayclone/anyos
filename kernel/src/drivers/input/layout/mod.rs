//! Keyboard layout definitions and scancode-to-character translation.
//!
//! Each layout provides 4 mapping layers indexed by PS/2 scancode (0..128):
//!   - `normal`:      no modifiers
//!   - `shift`:       Shift held
//!   - `altgr`:       AltGr (Right Alt) held
//!   - `shift_altgr`: Shift + AltGr held
//!
//! The active layout is selected at runtime via [`set_layout`] / [`get_layout`].
//! Translation is device-agnostic: both PS/2 and USB-HID keyboards feed
//! scancodes through the same [`translate`] function.

mod ch;
mod de;
mod fr;
mod pl;
mod us;
mod windows_keys;

use crate::sync::spinlock::Spinlock;

/// Layout identifier — each variant corresponds to a static layout definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum LayoutId {
    UsQwerty = 0,
    DeDe = 1,
    DeCh = 2,
    FrFr = 3,
    PlPl = 4,
    EsEs = 5,
}

/// Metadata about a layout, exposed via SYS_KBD_LIST_LAYOUTS.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct LayoutInfo {
    pub id: u32,
    pub code: [u8; 8],  // e.g. b"en-US\0\0\0"
    pub label: [u8; 4], // e.g. b"US\0\0" (tray icon text)
}
// Programs read it as bytes: the fields, without a gap.
const _: () = assert!(core::mem::size_of::<LayoutInfo>() == 4 + 8 + 4);

pub const LAYOUT_COUNT: usize = 6;

pub static LAYOUT_INFOS: [LayoutInfo; LAYOUT_COUNT] = [
    LayoutInfo {
        id: 0,
        code: *b"en-US\0\0\0",
        label: *b"US\0\0",
    },
    LayoutInfo {
        id: 1,
        code: *b"de-DE\0\0\0",
        label: *b"DE\0\0",
    },
    LayoutInfo {
        id: 2,
        code: *b"de-CH\0\0\0",
        label: *b"CH\0\0",
    },
    LayoutInfo {
        id: 3,
        code: *b"fr-FR\0\0\0",
        label: *b"FR\0\0",
    },
    LayoutInfo {
        id: 4,
        code: *b"pl-PL\0\0\0",
        label: *b"PL\0\0",
    },
    LayoutInfo {
        id: 5,
        code: *b"es-ES\0\0\0",
        label: *b"ES\0\0",
    },
];

pub use libkeymap::KeyboardLayout;

static LAYOUT_ES: KeyboardLayout = libkeymap::spanish(us::LAYOUT_US.normal, us::LAYOUT_US.shift);

/// Currently active keyboard layout.
static ACTIVE_LAYOUT: Spinlock<LayoutId> = Spinlock::new(LayoutId::UsQwerty);

pub fn set_layout(id: LayoutId) {
    *ACTIVE_LAYOUT.lock() = id;
}

pub fn get_layout() -> LayoutId {
    *ACTIVE_LAYOUT.lock()
}

pub fn layout_id_from_u32(v: u32) -> Option<LayoutId> {
    match v {
        0 => Some(LayoutId::UsQwerty),
        1 => Some(LayoutId::DeDe),
        2 => Some(LayoutId::DeCh),
        3 => Some(LayoutId::FrFr),
        4 => Some(LayoutId::PlPl),
        5 => Some(LayoutId::EsEs),
        _ => None,
    }
}

fn layout_from_id(id: LayoutId) -> &'static KeyboardLayout {
    match id {
        LayoutId::UsQwerty => &us::LAYOUT_US,
        LayoutId::DeDe => &de::LAYOUT_DE,
        LayoutId::DeCh => &ch::LAYOUT_CH,
        LayoutId::FrFr => &fr::LAYOUT_FR,
        LayoutId::PlPl => &pl::LAYOUT_PL,
        LayoutId::EsEs => &LAYOUT_ES,
    }
}

/// The virtual key of Windows for a key with a character, or 0
pub fn windows_key(scancode: u32) -> u32 {
    let id = get_layout();
    match layout_from_id(id).normal.get(scancode as usize) {
        Some(&plain) => windows_keys::character_key(id as usize, scancode, plain),
        None => 0,
    }
}

/// The sign on the Delete key of the number pad
pub fn decimal_separator() -> char {
    match get_layout() {
        LayoutId::DeDe | LayoutId::PlPl | LayoutId::EsEs => ',',
        _ => '.',
    }
}

/// Translate a physical keycode (PS/2 scancode, 0..127) to a character
/// using the active layout and current modifier state.
///
/// Returns `'\0'` if no character mapping exists for this key.
pub fn translate(scancode: u8, shift: bool, altgr: bool, caps_lock: bool) -> char {
    let layout = layout_from_id(get_layout());
    let idx = scancode as usize;
    if idx >= 128 {
        return '\0';
    }

    // AltGr takes priority (European convention).
    // If AltGr is held, check the altgr (or shift_altgr) layer first.
    // Fall through to normal/shift if the AltGr mapping is '\0'.
    if altgr {
        let ch = if shift {
            layout.shift_altgr[idx]
        } else {
            layout.altgr[idx]
        };
        if ch != '\0' {
            return ch;
        }
    }

    // CapsLock inverts shift only for alphabetic keys.
    let normal_ch = layout.normal[idx];
    let is_alpha = normal_ch.is_ascii_alphabetic() || matches!((normal_ch, layout.shift[idx]), ('ñ', 'Ñ') | ('ç', 'Ç'));
    let use_shift = if is_alpha { shift ^ caps_lock } else { shift };

    if use_shift {
        let ch = layout.shift[idx];
        if ch != '\0' {
            return ch;
        }
    }
    normal_ch
}
