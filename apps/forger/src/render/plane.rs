//! The view into a mirror that lies level, such as water.

/// The view `mvp` with all heights turned over at `level`. What lies below the
/// mirror is cut off: the near plane is laid into it. `steep` is how far the
/// view goes down on the way of one block ahead, at the lower edge.
/// `None` if nobody sees the mirror from above.
pub fn below(mvp: &[f32; 16], level: f32, steep: f32) -> Option<[f32; 16]> {
    if steep <= 0.001 {
        return None;
    }
    let mut m = *mvp;
    for i in 0..4 {
        m[12 + i] += m[4 + i] * 2.0 * level;
        m[4 + i] = -m[4 + i];
    }
    // The depth is the height above the mirror, in parts of the largest one
    // that fits into the picture so far ahead.
    let k = 2.0 / steep;
    // A little below, or there would be a gap at the shore.
    for (i, height) in [0.0, 1.0, 0.0, 0.04 - level].into_iter().enumerate() {
        m[i * 4 + 2] = height * k - m[i * 4 + 3];
    }
    Some(m)
}
