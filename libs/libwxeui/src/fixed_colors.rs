//! System colors that are the same in every theme.
//!
//! Classic Win32 clients do not opt into a dark client area simply by running
//! on a dark desktop. Their fixed black glyphs (including stock pens) must
//! contrast with COLOR_WINDOW and COLOR_BTNFACE. Programs put the text color
//! of menus on surfaces of their own, so it stays dark too.

/// The COLORREF of this index, or None if it follows the desktop.
pub const fn fixed_color(index: usize) -> Option<u32> {
    Some(match index {
        4 | 15 | 30 => 0xf0f0f0,    // COLOR_MENU, COLOR_BTNFACE, COLOR_MENUBAR
        5 | 20 => 0xffffff,         // COLOR_WINDOW, COLOR_BTNHIGHLIGHT
        7 | 8 | 18 | 23 => 0,       // COLOR_MENUTEXT, WINDOWTEXT, BTNTEXT, INFOTEXT
        16 => 0xa0a0a0,             // COLOR_BTNSHADOW
        17 => 0x6d6d6d,             // COLOR_GRAYTEXT
        21 => 0x696969,             // COLOR_3DDKSHADOW
        22 => 0xe3e3e3,             // COLOR_3DLIGHT
        24 => 0xe1ffff,             // COLOR_INFOBK
        _ => return None,
    })
}
