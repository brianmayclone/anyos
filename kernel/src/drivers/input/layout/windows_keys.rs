//! The virtual keys of Windows for the keys with a character. A key that has
//! no letter and no digit gets one of the "OEM" keys, another one with each
//! layout. The Windows layer and its libraries read this file as well.

/// Scan codes of the keys that have an OEM key in at least one layout
const SCANS: [u8; 13] = [0x0c, 0x0d, 0x1a, 0x1b, 0x27, 0x28, 0x29, 0x2b, 0x32, 0x33, 0x34, 0x35, 0x56];
const US: [u8; 13] = [0xbd, 0xbb, 0xdb, 0xdd, 0xba, 0xde, 0xc0, 0xdc, 0, 0xbc, 0xbe, 0xbf, 0xe2];
/// In the order of `LayoutId`
const OEM: [[u8; 13]; 6] = [
    US,
    [0xdb, 0xdd, 0xba, 0xbb, 0xc0, 0xde, 0xdc, 0xbf, 0, 0xbc, 0xbe, 0xbd, 0xe2],
    [0xdb, 0xdd, 0xba, 0xc0, 0xde, 0xdc, 0xbf, 0xdf, 0, 0xbc, 0xbe, 0xbd, 0xe2],
    [0xdb, 0xbb, 0xdd, 0xba, 0, 0xc0, 0xde, 0xdc, 0xbc, 0xbe, 0xbf, 0xdf, 0xe2],
    US, // Polish (programmers)
    [0xdb, 0xdd, 0xba, 0xbb, 0xc0, 0xde, 0xdc, 0xbf, 0, 0xbc, 0xbe, 0xbd, 0xe2], // Spain
];

/// The OEM key at `scan`, or 0
pub fn oem_key(layout: usize, scan: u32) -> u32 {
    let place = SCANS.iter().position(|&known| u32::from(known) == scan);
    place.and_then(|place| OEM.get(layout).map(|keys| u32::from(keys[place]))).unwrap_or(0)
}

/// The key at `scan`, or 0. `plain` is its character without Shift.
pub fn character_key(layout: usize, scan: u32, plain: char) -> u32 {
    match scan {
        2..=11 => u32::from(b"1234567890"[scan as usize - 2]),
        _ if plain.is_ascii_alphabetic() => plain.to_ascii_uppercase() as u32,
        _ => oem_key(layout, scan),
    }
}
