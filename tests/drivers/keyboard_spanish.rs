// SPDX-License-Identifier: MIT
//! Host checks of the shared PS/2 and USB HID layout, without a device.
#![allow(dead_code)]
extern crate self as libkeymap;
#[path = "../../libs/libkeymap/src/lib.rs"]
mod tables;
pub use tables::{compose, is_accent, spanish, KeyboardLayout};

mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self { Self(std::sync::Mutex::new(value)) }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> { self.0.lock().unwrap() }
        }
    }
}
#[path = "../../kernel/src/drivers/input/layout/mod.rs"]
mod layout;

#[test]
fn spanish_iso() {
    use layout::*;
    for (id, info) in LAYOUT_INFOS.iter().enumerate() {
        assert_eq!(info.id as usize, id);
        assert_eq!(layout_id_from_u32(info.id).unwrap() as u32, info.id);
    }
    assert_eq!(layout_id_from_u32(4), Some(LayoutId::PlPl));
    assert_eq!(&LAYOUT_INFOS[5].code[..5], b"es-ES");
    set_layout(LayoutId::EsEs);
    for (key, plain, shifted) in [
        (0x27, 'ñ', 'Ñ'), (0x2b, 'ç', 'Ç'), (0x0d, '¡', '¿'), (0x04, '3', '·'),
        (0x56, '<', '>'), (0x15, 'y', 'Y'), (0x29, 'º', 'ª'),
    ] {
        assert_eq!(translate(key, false, false, false), plain);
        assert_eq!(translate(key, true, false, false), shifted);
        assert_ne!(windows_key(key.into()), 0);
    }
    assert_eq!(translate(0x27, false, false, true), 'Ñ');
    assert_eq!(translate(0x27, true, false, true), 'ñ');
    assert_eq!(translate(0x0d, false, false, true), '¡');
    for (key, ch) in [(0x03, '@'), (0x12, '€'), (0x1a, '['), (0x1b, ']'), (0x28, '{'), (0x2b, '}')] {
        assert_eq!(translate(key, false, true, false), ch);
    }
    assert_eq!(decimal_separator(), ',');
    set_layout(LayoutId::PlPl);
    assert_eq!(translate(0x1e, false, true, false), 'ą');
}

#[test]
fn accents() {
    for (accent, plain, joined) in [
        ('´', "aeiouyAEIOUY", "áéíóúýÁÉÍÓÚÝ"), ('`', "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        ('^', "aeiouAEIOU", "âêîôûÂÊÎÔÛ"), ('¨', "aeiouyAEIOUY", "äëïöüÿÄËÏÖÜŸ"),
    ] {
        assert!(is_accent(accent));
        assert_eq!(plain.chars().map(|c| compose(accent, c).unwrap()).collect::<String>(), joined);
        assert_eq!(compose(accent, ' '), Some(accent));
        assert_eq!(compose(accent, 'x'), None);
    }
    assert_eq!(compose('`', 'y'), None);
    assert_eq!(compose('^', 'Y'), None);
    assert_eq!(compose('+', 'a'), None);
    assert!(!is_accent('ñ') && !is_accent('+'));
}
