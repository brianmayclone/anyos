// SPDX-License-Identifier: MIT
//! Spanish ISO, Spain. Letter positions follow US QWERTY. The accent keys
//! return spacing marks, `compose` joins them with the next letter.
#![cfg_attr(not(test), no_std)]

/// A keyboard layout: 4 layers of 128 chars each, indexed by PS/2 scancode.
pub struct KeyboardLayout {
    pub normal: [char; 128],
    pub shift: [char; 128],
    pub altgr: [char; 128],
    pub shift_altgr: [char; 128],
}

/// Build the Spanish ISO layout from the two US QWERTY layers.
pub const fn spanish(normal: [char; 128], shift: [char; 128]) -> KeyboardLayout {
    KeyboardLayout {
        normal: {
            let mut m = normal;
            m[0x0c] = '\'';
            m[0x0d] = '¡';
            m[0x1a] = '`';
            m[0x1b] = '+';
            m[0x27] = 'ñ';
            m[0x28] = '´';
            m[0x29] = 'º';
            m[0x2b] = 'ç';
            m[0x35] = '-';
            m[0x56] = '<';
            m
        },
        shift: {
            let mut m = shift;
            m[0x03] = '"';
            m[0x04] = '·';
            m[0x07] = '&';
            m[0x08] = '/';
            m[0x09] = '(';
            m[0x0a] = ')';
            m[0x0b] = '=';
            m[0x0c] = '?';
            m[0x0d] = '¿';
            m[0x1a] = '^';
            m[0x1b] = '*';
            m[0x27] = 'Ñ';
            m[0x28] = '¨';
            m[0x29] = 'ª';
            m[0x2b] = 'Ç';
            m[0x33] = ';';
            m[0x34] = ':';
            m[0x35] = '_';
            m[0x56] = '>';
            m
        },
        altgr: {
            let mut m = ['\0'; 128];
            m[0x02] = '|';
            m[0x03] = '@';
            m[0x04] = '#';
            m[0x05] = '~';
            m[0x06] = '€';
            m[0x0c] = '\\';
            m[0x12] = '€';
            m[0x1a] = '[';
            m[0x1b] = ']';
            m[0x28] = '{';
            m[0x29] = '\\';
            m[0x2b] = '}';
            m
        },
        shift_altgr: ['\0'; 128],
    }
}

/// Whether this sign of the Spanish keyboard waits for a letter.
pub const fn is_accent(sign: char) -> bool {
    matches!(sign, '´' | '`' | '^' | '¨')
}

/// The letter with the accent typed before it. A space gives the accent itself.
pub fn compose(accent: char, letter: char) -> Option<char> {
    if letter == ' ' {
        return Some(accent);
    }
    let letters = match accent {
        '´' => "áéíóúýÁÉÍÓÚÝ",
        '`' => "àèìòù\0ÀÈÌÒÙ\0",
        '^' => "âêîôû\0ÂÊÎÔÛ\0",
        '¨' => "äëïöüÿÄËÏÖÜŸ",
        _ => return None,
    };
    let place = "aeiouyAEIOUY".find(letter)?;
    letters.chars().nth(place).filter(|&c| c != '\0')
}
