// SPDX-License-Identifier: MIT
//! Spanish ISO, Spain. Letter positions follow US QWERTY. As with the
//! German layout, accent keys return spacing marks.
use super::{us::LAYOUT_US, KeyboardLayout};

pub static LAYOUT_ES: KeyboardLayout = KeyboardLayout {
    normal: {
        let mut m = LAYOUT_US.normal;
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
        let mut m = LAYOUT_US.shift;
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
};
