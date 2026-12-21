//! Commands that the host desktop may consume before the VM receives them.
//! Set-1 positions use bit 7 to indicate an E0 prefix, just like input::scan.
pub const SHORTCUTS: &[(&str, &[u8])] = &[
    ("Ctrl + Alt + Del", &[0x1d, 0x38, 0xd3]),
    ("Ctrl + Shift + Esc", &[0x1d, 0x2a, 0x01]),
    ("Alt + Tab", &[0x38, 0x0f]),
    ("Alt + F4", &[0x38, 0x3e]),
    ("Super", &[0xdb]),
    ("Super + R", &[0xdb, 0x13]),
    ("Super + E", &[0xdb, 0x12]),
];

pub fn send(index: u32, mut emit: impl FnMut(u8, bool)) {
    if let Some(&(_, keys)) = SHORTCUTS.get(index as usize) {
        for &key in keys {
            emit(key, true);
        }
        for &key in keys.iter().rev() {
            emit(key, false);
        }
    }
}
