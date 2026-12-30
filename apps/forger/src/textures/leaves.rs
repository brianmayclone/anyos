//! Paint into the existing foliage layers while generating both atlases.
//! Alpha belongs to the material. Blend the contour into the darker leaves
//! behind it, including the relief, rather than punching holes in shadows.

use super::fine::{smooth, Point};
use crate::math::{sin_cos, sqrt};

fn lay(cell: &mut Point, color: [f32; 3], light: f32, height: f32, amount: f32) {
    for (old, c) in cell.0.iter_mut().zip(color) {
        *old += (c + light - *old) * amount;
    }
    cell.1 += (height - cell.1) * amount;
}

/// A rounded blade with shallow lobes, side veins and a raised midrib.
/// Coordinates run from stem to tip and across the width, both in -1..1.
pub(super) fn oak(cell: &mut Point, a: f32, b: f32, color: [f32; 3], rise: f32, blur: f32) {
    if a.abs() >= 1.0 || b.abs() > 1.0 {
        return;
    }
    let wave = sin_cos(a * 14.0 - b * 1.8).0;
    let width = sqrt(1.0 - a * a) * (0.86 + a * 0.13 + wave * 0.10);
    let margin = width - b.abs();
    if margin <= -blur {
        return;
    }
    let rib = 1.0 - smooth(0.0, 0.085 + blur * 0.3, b.abs());
    let branch = (a - b.abs() * 0.32 + 1.5) * 2.25;
    let line = (branch - (branch + 0.5) as i32 as f32).abs();
    let veins = (1.0 - smooth(0.0, 0.07, line)) * (1.0 - b.abs());
    let arch = margin.max(0.0);
    let light = a * 9.0 + b * 7.0 + 26.0 * arch + rib * 18.0 + veins * 12.0 - 16.0;
    lay(cell, color, light, rise + arch * 1.7 + rib * 0.38, smooth(-blur, blur, margin));
}

/// Rows of short shoots fan out from a branch. Offset the two ranks
/// so that needles do not line up across a stem.
fn spruce(cell: &mut Point, a: f32, b: f32, blur: f32, shade: f32) {
    if a.abs() >= 1.0 || b.abs() >= 1.0 {
        return;
    }
    let cross = b.abs();
    let along = (a - cross * 0.63 + 1.0) * 0.5;
    let row = along * 14.0 + if b < 0.0 { 0.5 } else { 0.0 };
    let i = (row + 0.5).max(0.0) as i32 as f32;
    let sway = sin_cos(i * 3.8 + b + shade).0;
    let reach = (1.0 - along * along) * (0.81 + 0.14 * sway);
    let span = (row - i).abs() + cross * 0.28;
    let edge = (0.43 - span).min((reach - cross) * 5.0).min(row);
    let rib = 1.0 - smooth(0.0, 0.055 + blur, cross);
    let cover = smooth(-blur, blur, edge).max(rib) * smooth(0.0, 0.16, 1.0 - a.abs());
    let light = 16.0 * cross + 10.0 * sway + 12.0 * a + shade - 9.0 * rib;
    lay(cell, [37.0, 79.0, 60.0], light, 6.0 + cover + rib, cover);
}

/// Give each shoot a different length and angle. Work only inside
/// its bounding square and wrap at the sides of the tile.
fn sprays(tile: &mut [Point], size: usize) {
    let n = size as i32;
    for i in 0..24 {
        let (s, c) = sin_cos(i as f32 * 2.4);
        let x = ((0.5 + 0.44 * c) * size as f32) as i32;
        let y = ((i % 6) * n + n / 2) / 6;
        let half = (0.17 + 0.045 * s) * size as f32;
        let radius = (half * 1.2) as i32 + 1;
        let (sin, cos) = sin_cos(c * 0.8 + s * 0.35);
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                let (u, v) = (dx as f32 / half, dy as f32 / half);
                let at = (y + dy).rem_euclid(n) * n + (x + dx).rem_euclid(n);
                spruce(&mut tile[at as usize], v * cos + u * sin,
                       (u * cos - v * sin) * 2.2, 4.0 / half, 7.0 * s);
            }
        }
    }
}

/// The upper-face tile keeps a bed of foliage around the single motif.
/// These bounds are also the texture coordinates of the free-standing leaf.
pub(crate) fn uv(t: f32, across: f32) -> (f32, f32) {
    (0.5 + 0.34 * across, 0.93 - 0.86 * t)
}

pub(super) fn foreground(tile: &mut [Point], size: usize, needles: bool) {
    if needles {
        return sprays(tile, size);
    }
    let (left, bottom) = uv(0.0, -1.0);
    let (right, top) = uv(1.0, 1.0);
    let step = 1.0 / size as f32;
    for (i, p) in tile.iter_mut().enumerate() {
        let v = (i / size) as f32 * step + step * 0.5;
        let u = (i % size) as f32 * step + step * 0.5;
        let a = 2.0 * (bottom - v) / (bottom - top) - 1.0;
        let b = 2.0 * (u - left) / (right - left) - 1.0;
        if a.abs() < 1.0 && b.abs() < 1.0 {
            oak(p, a, b, [67.0, 128.0, 51.0], 7.0, 0.08);
        }
    }
}

#[test]
fn oak_edge_blends_relief_and_colour() {
    let background = ([25.0, 60.0, 20.0], 1.0);
    let mut blade = [background; 3];
    for (p, b) in blade.iter_mut().zip([0.0, 0.76, 1.0]) {
        oak(p, 0.0, b, [70.0, 125.0, 50.0], 7.0, 0.08);
    }
    let [rib, edge, air] = blade;
    assert_eq!(air, background);
    assert!(rib.1 > edge.1 && edge.1 > air.1);
    assert!(rib.0[1] > edge.0[1] && edge.0[1] > air.0[1]);
}
