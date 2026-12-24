//! Symbols for "worked" and "failed" where libanyui is not loaded, in the
//! same shape as those of libanyui. Texts beside them keep their colour.
//!
//! A function says whether a point belongs to the symbol. The unit is a
//! sixteenth of a logical pixel from the centre.

/// Half the side of a symbol in logical pixels.
pub const REACH: i32 = 7;

fn ring(x: i32, y: i32) -> bool {
    (93 * 93..=111 * 111).contains(&(x * x + y * y))
}

/// Whether a point is at most `half` away from the line between two points.
fn stroke(x: i32, y: i32, a: (i32, i32), b: (i32, i32), half: i32) -> bool {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = dx * dx + dy * dy;
    let along = ((x - a.0) * dx + (y - a.1) * dy).clamp(0, length);
    let (ex, ey) = (x - a.0 - dx * along / length, y - a.1 - dy * along / length);
    ex * ex + ey * ey <= half * half
}

/// Cross in a circle
pub fn failed(x: i32, y: i32) -> bool {
    ring(x, y) || stroke(x.abs(), y.abs(), (0, 0), (34, 34), 10)
}

/// Check in a circle
pub fn worked(x: i32, y: i32) -> bool {
    ring(x, y) || stroke(x, y, (-44, 4), (-12, 34), 10) || stroke(x, y, (-12, 34), (44, -28), 10)
}
