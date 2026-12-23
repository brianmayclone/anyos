//! The keyboard layout of the desktop, for programs that ask which character a
//! key has. The tables are those of the kernel.
use anyos_std::{kbd, String};

pub struct KeyboardLayout {
    pub normal: [char; 128],
    pub shift: [char; 128],
    pub altgr: [char; 128],
    pub shift_altgr: [char; 128],
}
#[path = "../../../kernel/src/drivers/input/layout/ch.rs"]
mod ch;
#[path = "../../../kernel/src/drivers/input/layout/de.rs"]
mod de;
#[path = "../../../kernel/src/drivers/input/layout/fr.rs"]
mod fr;
#[path = "../../../kernel/src/drivers/input/layout/pl.rs"]
mod pl;
#[path = "../../../kernel/src/drivers/input/layout/us.rs"]
mod us;

pub fn current() -> u32 {
    kbd::get_layout()
}

/// Number of characters per layer, one for each scan code.
pub const KEYS: usize = 0x57;

/// The four layers one after the other: plain, Shift, AltGr and both. A key
/// without a character has a space, as the space bar is known anyway.
pub fn table(layout: u32) -> String {
    let l = match layout {
        1 => &de::LAYOUT_DE,
        2 => &ch::LAYOUT_CH,
        3 => &fr::LAYOUT_FR,
        4 => &pl::LAYOUT_PL,
        _ => &us::LAYOUT_US,
    };
    [&l.normal, &l.shift, &l.altgr, &l.shift_altgr]
        .iter()
        .flat_map(|layer| layer[..KEYS].iter())
        .map(|&c| if c < ' ' { ' ' } else { c })
        .collect()
}
