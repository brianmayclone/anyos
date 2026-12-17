//! Artwork for a native WXE window before its application supplies an HICON.
//! Keep the lease on the actual window host, including standalone dialogs.
use crate::dock_icon;

pub fn fallback() -> Option<dock_icon::Published> {
    const EDGE: u32 = 128;
    let mut pixels = anyos_std::Vec::with_capacity((EDGE * EDGE * 4) as usize);
    for y in 0..EDGE {
        for x in 0..EDGE {
            // A rounded azure tile with four inset panes. Sample the outline
            // at four times the final resolution for smooth magnification.
            let mut coverage = 0;
            for dy in 0..4 {
                for dx in 0..4 {
                    let u = (4 * x + dx).abs_diff(255).saturating_sub(139);
                    let v = (4 * y + dy).abs_diff(255).saturating_sub(139);
                    coverage += u32::from(u * u + v * v <= 116 * 116);
                }
            }
            let pane = |i| (27..61).contains(&i) || (67..101).contains(&i);
            let tint = (2 * y + x) / 3;
            let rgb = if pane(x) && pane(y) {
                0x00ffffff
            } else {
                (24 - tint / 7) << 16 | (181 - tint) << 8 | (254 - tint / 4)
            };
            pixels.extend_from_slice(&((coverage * 255 / 16) << 24 | rgb).to_le_bytes());
        }
    }
    dock_icon::publish(EDGE, EDGE, &pixels)
}
