//! Map Windows virtual keys to the same set-1 physical codes that drive the
//! active anyOS layout. The E0 prefix becomes lParam bit 24 for key messages.
use crate::drivers::input::layout;

fn virtual_key(scan: u32) -> u32 {
    match scan {
        1 => 27,
        2..=10 => scan + 47,
        11 => 48,
        14 => 8,
        15 => 9,
        28 | 0xe01c => 13,
        29 => 0xa2,
        42 => 0xa0,
        54 => 0xa1,
        55 => 0x6a,
        56 => 0xa4,
        57 => 32,
        58 => 0x14,
        59..=68 => scan + 0x70 - 59,
        69 => 0x90,
        70 => 0x91,
        0x47..=0x53 => [
            0x67, 0x68, 0x69, 0x6d, 0x64, 0x65, 0x66, 0x6b, 0x61, 0x62, 0x63, 0x60, 0x6e,
        ][scan as usize - 0x47],
        0x57 | 0x58 => scan + 0x7a - 0x57,
        0xe01d => 0xa3,
        0xe035 => 0x6f,
        0xe037 => 0x2c,
        0xe038 => 0xa5,
        0xe047..=0xe053 => [
            0x24, 0x26, 0x21, 0, 0x25, 0, 0x27, 0, 0x23, 0x28, 0x22, 0x2d, 0x2e,
        ][scan as usize - 0xe047],
        0xe05b..=0xe05d => scan & 255,
        12..=13 | 16..=27 | 30..=41 | 43..=53 | 86 => {
            match layout::translate(scan as u8, false, false, false).to_ascii_uppercase() {
                c @ 'A'..='Z' => c as u32,
                '+' | '=' => 0xbb,
                ',' => 0xbc,
                '-' => 0xbd,
                '.' => 0xbe,
                _ if layout::get_layout() as u32 == 0 => match scan {
                    26 => 0xdb,
                    27 => 0xdd,
                    39 => 0xba,
                    40 => 0xde,
                    41 => 0xc0,
                    43 => 0xdc,
                    53 => 0xbf,
                    86 => 0xe2,
                    _ => 0,
                },
                _ => match scan {
                    12 => 0xdb,
                    13 => 0xdd,
                    26 => 0xba,
                    39 => 0xc0,
                    40 => 0xde,
                    41 => 0xdc,
                    43 => 0xbf,
                    53 => 0xbf,
                    86 => 0xe2,
                    _ => 0,
                },
            }
        }
        _ => 0,
    }
}

fn scan_code(vk: u32) -> u32 {
    let key = match vk {
        0x10..=0x12 => 0xa0 + (vk - 0x10) * 2,
        1..=255 => vk,
        _ => return 0,
    };
    (1..=0x58)
        .chain(0xe01c..=0xe05d)
        .find(|&s| virtual_key(s) == key)
        .unwrap_or(0)
}

pub(super) fn map(code: u32, kind: u32) -> u32 {
    match kind {
        0 => scan_code(code) & 255,
        1 | 3 => match virtual_key(code) {
            v @ 0xa0..=0xa5 if kind == 1 => 0x10 + (v - 0xa0) / 2,
            v => v,
        },
        2 => match code {
            8 | 9 | 13 | 27 | 32 | 65..=90 => code,
            _ => layout::translate(scan_code(code) as u8, false, false, false) as u32,
        },
        4 => scan_code(code),
        _ => 0,
    }
}

/// Key messages name Shift, Ctrl and Alt without their side. Only the scan
/// code tells it.
pub(super) fn pressed(vk: u32) -> (u32, u32) {
    let named = if (0xa0..=0xa5).contains(&vk) { 0x10 + (vk - 0xa0) / 2 } else { vk };
    (named, message(vk))
}

pub(super) fn message(vk: u32) -> u32 {
    let scan = scan_code(vk);
    1 | ((scan & 255) << 16) | (((scan >> 8 == 0xe0) as u32) << 24)
}
