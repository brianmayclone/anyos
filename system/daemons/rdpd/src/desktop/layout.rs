//! Compile in the hardware driver's immutable keyboard tables. Query
//! anyOS for the active layout on each key so live layout changes apply.
#[path = "../../../../../kernel/src/drivers/input/layout/ch.rs"]
mod ch;
#[path = "../../../../../kernel/src/drivers/input/layout/de.rs"]
mod de;
#[path = "../../../../../kernel/src/drivers/input/layout/fr.rs"]
mod fr;
#[path = "../../../../../kernel/src/drivers/input/layout/pl.rs"]
mod pl;
#[path = "../../../../../kernel/src/drivers/input/layout/us.rs"]
mod us;

struct KeyboardLayout {
    normal: [char; 128],
    shift: [char; 128],
    altgr: [char; 128],
    shift_altgr: [char; 128],
}

pub(super) fn translate(id: u32, index: usize, mods: u32) -> char {
    let layout = match id {
        0 => &us::LAYOUT_US,
        1 => &de::LAYOUT_DE,
        2 => &ch::LAYOUT_CH,
        3 => &fr::LAYOUT_FR,
        4 => &pl::LAYOUT_PL,
        _ => return '\0',
    };
    let shift = mods & 1 != 0;
    if mods & 16 != 0 {
        let ch = if shift {
            layout.shift_altgr[index]
        } else {
            layout.altgr[index]
        };
        if ch != '\0' {
            return ch;
        }
    }
    let ch = layout.normal[index];
    let uppercase = shift ^ (mods & 8 != 0 && ch.is_ascii_alphabetic());
    if uppercase && layout.shift[index] != '\0' {
        return layout.shift[index];
    }
    ch
}
