//! The picture of an Android app that has none of its own.
use anyos_std::Vec;

pub const SIDE: u32 = 128;

/// A white shield with a keyhole on a blue tile, as bytes in BGRA order.
pub fn neutral() -> Vec<u8> {
    let mut pixels = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for y in -64i32..64 {
        for x in -64i32..64 {
            let u = (x.abs() - 36).max(0);
            let v = (y.abs() - 36).max(0);
            let key = x * x + (y + 6) * (y + 6) < 110 || (x.abs() <= 5 && (0..=17).contains(&y));
            let shield = x.abs() < 35 && y >= -43 + x.abs() / 3 && y < 45 - x.abs() * x.abs() / 35;
            let color: u32 = if u * u + v * v > 26 * 26 {
                0
            } else if shield && !key {
                0xffffffff
            } else {
                0xff2856bd
            };
            pixels.extend_from_slice(&color.to_le_bytes());
        }
    }
    pixels
}
