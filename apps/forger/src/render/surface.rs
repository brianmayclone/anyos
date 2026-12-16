//! Reflection acceleration data, rebuilt only when the local chunk map changes.

use crate::world::SEA_LEVEL;

pub(super) const SIZE: usize = 8 * 16;
const WATER_TOP: u8 = (SEA_LEVEL + 1) as u8;
const RANGE: u8 = 32;
const _: () = assert!(RANGE < WATER_TOP);

/// Keep the RGB and height of every exposed column. A reflected ray starts
/// at sea level and travels upwards, so submerged heights can instead store
/// the distance to the nearest exposed column. Two sweeps over the 8-neighbour
/// grid give the exact Chebyshev distance d (saturated at RANGE + 1).
///
/// The shader advances by max(32 - alpha_byte, 0.65). Subtracting one cell
/// from d accounts for a ray starting anywhere inside the sampled cell.
/// A clear outer ring makes clamped UVs miss outside the local map.
pub(super) fn encode_clearance(pixels: &mut [[u8; 4]]) {
    assert_eq!(pixels.len(), SIZE * SIZE);
    for (i, p) in pixels.iter_mut().enumerate() {
        if p[3] <= WATER_TOP
            || i < SIZE
            || i >= SIZE * (SIZE - 1)
            || i % SIZE == 0
            || i % SIZE == SIZE - 1
        {
            p[3] = 0;
        }
    }

    // Exposed columns seed the sweeps at RANGE + 1 without losing height.
    for i in SIZE + 1..SIZE * (SIZE - 1) - 1 {
        if pixels[i][3] == 0 && i % SIZE != 0 && i % SIZE != SIZE - 1 {
            let prev = pixels[i - 1][3]
                .max(pixels[i - SIZE - 1][3])
                .max(pixels[i - SIZE][3])
                .max(pixels[i - SIZE + 1][3]);
            pixels[i][3] = prev.saturating_sub(1).min(RANGE);
        }
    }
    for i in (SIZE + 1..SIZE * (SIZE - 1) - 1).rev() {
        if pixels[i][3] <= RANGE && i % SIZE != 0 && i % SIZE != SIZE - 1 {
            let next = pixels[i + 1][3]
                .max(pixels[i + SIZE - 1][3])
                .max(pixels[i + SIZE][3])
                .max(pixels[i + SIZE + 1][3]);
            pixels[i][3] = pixels[i][3].max(next.saturating_sub(1).min(RANGE));
        }
    }
}
