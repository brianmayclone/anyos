//! The scaffold around a house while it is being rebuilt.

use super::shape::*;

/// Posts stand just inside the two by two fields of a house.
const OUT: f32 = 0.93;
const TALL: f32 = 1.9;
const FLOORS: [f32; 2] = [0.72, 1.42];

/// `part` is how far the work is, 0 to 1: the upper floor comes later.
pub fn scaffold(s: &mut Shape, part: f32) {
    let floors = if part < 0.25 { 1 } else { 2 };
    let tall = if floors == 1 { 1.2 } else { TALL };
    s.paint(WOOD);
    for x in [-OUT, 0.0, OUT] {
        for z in [-OUT, OUT] {
            s.post([x, 0.1, z], tall, 0.028, 5);
        }
    }
    for x in [-OUT, OUT] {
        s.post([x, 0.1, 0.0], tall, 0.028, 5);
    }
    for y in &FLOORS[..floors] {
        for side in [-OUT, OUT] {
            s.paint(WOOD).block([0.0, *y, side], [2.0 * OUT, 0.035, 0.16]);
            s.block([side, *y, 0.0], [0.16, 0.035, 2.0 * OUT]);
            // A rail to hold on to.
            s.paint(DARK_WOOD).tube([-OUT, y + 0.3, side], [OUT, y + 0.3, side], 0.016, 0.016, 4);
            s.tube([side, y + 0.3, -OUT], [side, y + 0.3, OUT], 0.016, 0.016, 4);
        }
    }
    // Braces across the front and the back.
    for side in [-OUT, OUT] {
        s.tube([-OUT, 0.12, side], [0.0, FLOORS[0], side], 0.018, 0.018, 4);
        s.tube([OUT, 0.12, side], [0.0, FLOORS[0], side], 0.018, 0.018, 4);
    }
}
