// SPDX-License-Identifier: MIT
//! Virtual key codes. They name the key, not the character on it: "(" is the
//! key 8 or 9 with Shift, while the code 0x28 would be the cursor key Down.
use libanyui_client as ui;

/// Scan codes of the keys with a character, the block of digits aside.
const LETTERS: [(u32, &[u8]); 3] = [(0x10, b"QWERTYUIOP"), (0x1e, b"ASDFGHJKL"), (0x2c, b"ZXCVBNM")];
#[path = "../../../kernel/src/drivers/input/layout/windows_keys.rs"]
#[allow(dead_code)]
mod windows_keys;
/// The layouts whose main block has another sign than "/" at its place
const SLASH_ELSEWHERE: core::ops::RangeInclusive<u32> = 1..=3; // German, Swiss, French
/// Text without a known key.
const VK_PACKET: u32 = 0xe7;

/// The virtual key of a key event, None for keys without one.
pub fn virtual_key(k: &ui::KeyEvent, layout: u32) -> Option<u32> {
    let scan = k.keycode;
    // Digits and the decimal key of the number pad carry their scan code.
    const PAD: [u32; 13] = [0x67, 0x68, 0x69, 0, 0x64, 0x65, 0x66, 0, 0x61, 0x62, 0x63, 0x60, 0x6e];
    if let Some(&key) = scan.checked_sub(0x247).and_then(|i| PAD.get(i as usize)) {
        return (key != 0).then_some(key);
    }
    Some(match scan {
        ui::KEY_BACKSPACE => 8,
        ui::KEY_TAB => 9,
        ui::KEY_ENTER => 13,
        ui::KEY_ESCAPE => 27,
        ui::KEY_PAGE_UP => 0x21,
        ui::KEY_PAGE_DOWN => 0x22,
        ui::KEY_END => 0x23,
        ui::KEY_HOME => 0x24,
        ui::KEY_DELETE => 0x2e,
        ui::KEY_F1..=ui::KEY_F12 => 0x70 + scan - ui::KEY_F1,
        ui::KEY_LEFT => 37,
        ui::KEY_UP => 38,
        ui::KEY_RIGHT => 39,
        ui::KEY_DOWN => 40,
        // Modifier-only events carry a raw set-1 code and no text.
        // A standalone Alt must reach SDL before its shortcut key.
        0x2a | 0x36 if k.char_code == 0 => 0x10,
        0x1d if k.char_code == 0 => 0x11,
        0x38 if k.char_code == 0 => 0x12,
        0x3a if k.char_code == 0 => 0x14, // Caps Lock
        0x45 => 0x90, // Num Lock
        0x46 => 0x91, // Scroll Lock
        0x246 => 0x03, // Ctrl+Break (VK_CANCEL)
        // The slash key itself is somewhere else on these keyboards.
        0x35 if SLASH_ELSEWHERE.contains(&layout) && k.char_code == '/' as u32 => 0x6f,
        _ => return character_key(scan, k.char_code, k.ctrl(), layout),
    })
}

fn character_key(scan: u32, char_code: u32, ctrl: bool, layout: u32) -> Option<u32> {
    // Letters keep their code at any place, as on French or German keyboards.
    let letter = match char_code {
        1..=26 if ctrl => Some(char_code + 64),
        c if c < 128 && (c as u8).is_ascii_alphabetic() => Some((c as u8).to_ascii_uppercase() as u32),
        _ => None,
    };
    if letter.is_some() {
        return letter;
    }
    if char_code == 32 {
        return Some(32);
    }
    match scan {
        0x02..=0x0a => return Some(b'1' as u32 + scan - 2),
        0x0b => return Some(b'0' as u32),
        0x37 => return Some(0x6a), // number pad
        0x4a => return Some(0x6d),
        0x4e => return Some(0x6b),
        _ => {}
    }
    let oem = windows_keys::oem_key(layout as usize, scan);
    if oem != 0 {
        return Some(oem);
    }
    for (first, row) in LETTERS {
        if let Some(&key) = scan.checked_sub(first).and_then(|i| row.get(i as usize)) {
            return Some(u32::from(key));
        }
    }
    // Text that arrives without a key, as from a remote desktop.
    match char_code {
        0 => None,
        c if c < 128 && (c as u8).is_ascii_digit() => Some(c),
        0x2b..=0x2e => Some(0xbb + char_code - 0x2b),
        0x21..=0xffff => Some(VK_PACKET),
        _ => None,
    }
}
