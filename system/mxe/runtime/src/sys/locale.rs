//! Character classes and locale numbers.
use super::put;
use std::ffi::{c_char, c_int};

/// `_RuneLocale`. Inline functions such as `isalpha` read it directly.
#[repr(C, align(16))]
pub struct Runes([u8; 3264]);
pub static mut DEFAULT: Runes = Runes([0; 3264]);
pub static mut CURRENT: *const Runes = &raw const DEFAULT;

const TYPES: usize = 60;
const LOWER: usize = TYPES + 256 * 4;
const UPPER: usize = LOWER + 256 * 4;

fn class(c: u8) -> u32 {
    let mut t = 0;
    let mut set = |yes: bool, bit: u32| if yes { t |= bit };
    set(c.is_ascii_alphabetic(), 0x100);
    set(c.is_ascii_control(), 0x200);
    set(c.is_ascii_digit(), 0x400);
    set(c.is_ascii_graphic(), 0x800);
    set(c.is_ascii_lowercase(), 0x1000);
    set(c.is_ascii_punctuation(), 0x2000);
    set(matches!(c, 9..=13 | 32), 0x4000);
    set(c.is_ascii_uppercase(), 0x8000);
    set(c.is_ascii_hexdigit(), 0x10000);
    set(matches!(c, 9 | 32), 0x20000);
    set(c.is_ascii_graphic() || c == 32, 0x40000);
    t | (c as char).to_digit(16).unwrap_or(0)
}

pub fn init() {
    unsafe {
        let base = &raw mut DEFAULT as *mut u8;
        std::ptr::copy_nonoverlapping(b"RuneMagA".as_ptr(), base, 8);
        std::ptr::copy_nonoverlapping(b"NONE".as_ptr(), base.add(8), 4);
        for c in 0..=255u8 {
            let i = c as usize * 4;
            put(base, TYPES + i, if c < 128 { class(c) } else { 0 });
            put(base, LOWER + i, c.to_ascii_lowercase() as i32);
            put(base, UPPER + i, c.to_ascii_uppercase() as i32);
        }
        extern "C" {
            fn setlocale(category: c_int, name: *const c_char) -> *mut c_char;
        }
        // Programs start in the C locale. musl always handles UTF-8 there
        // once a character set has been chosen explicitly.
        setlocale(6, c"C".as_ptr());
    }
}

fn wide_class(c: c_int) -> u32 {
    if (0..128).contains(&c) {
        return class(c as u8);
    }
    let Some(c) = char::from_u32(c as u32) else { return 0 };
    let mut t = 0;
    let mut set = |yes: bool, bit: u32| if yes { t |= bit };
    set(c.is_alphabetic(), 0x100);
    set(c.is_control(), 0x200);
    set(!c.is_whitespace() && !c.is_control(), 0x800);
    set(c.is_lowercase(), 0x1000);
    set(!c.is_alphanumeric() && !c.is_whitespace() && !c.is_control(), 0x2000);
    set(c.is_whitespace(), 0x4000);
    set(c.is_uppercase(), 0x8000);
    set(!c.is_control(), 0x40000);
    t
}
pub extern "C" fn maskrune(c: c_int, mask: u64) -> c_int {
    (wide_class(c) & mask as u32) as c_int
}
pub extern "C" fn istype(c: c_int, mask: u64) -> c_int {
    (maskrune(c, mask) != 0) as c_int
}
pub extern "C" fn to_lower(c: c_int) -> c_int {
    char::from_u32(c as u32).and_then(|c| c.to_lowercase().next()).map_or(c, |c| c as c_int)
}
pub extern "C" fn to_upper(c: c_int) -> c_int {
    char::from_u32(c as u32).and_then(|c| c.to_uppercase().next()).map_or(c, |c| c as c_int)
}

/// all, collate, ctype, monetary, numeric, time, messages
const CATEGORY: [c_int; 7] = [6, 3, 0, 4, 1, 2, 5];
pub unsafe extern "C" fn setlocale(category: c_int, name: *const c_char) -> *mut c_char {
    match CATEGORY.get(category as usize) {
        Some(&c) => libc::setlocale(c, name),
        None => std::ptr::null_mut(),
    }
}
/// Mask bits: collate, ctype, messages, monetary, numeric, time.
pub unsafe extern "C" fn newlocale(mask: c_int, name: *const c_char, base: *mut libc::c_void) -> *mut libc::c_void {
    let mask = super::bits(mask as u32, &[(1, 1 << 3), (2, 1), (4, 1 << 5), (8, 1 << 4), (16, 1 << 1), (32, 1 << 2)]);
    libc::newlocale(mask as c_int, name, base.cast()).cast()
}
