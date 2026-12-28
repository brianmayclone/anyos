//! Two ways for a railway to the north: straight through whatever is in
//! between, and a longer one that keeps to the low land and the water.

use alloc::vec::Vec;

use super::line::{Lines, PASS};
use super::wild;
use crate::world::SEA_LEVEL;

/// The two ways, as the story asks for them.
pub const STRAIGHT: u8 = 0;
pub const COAST: u8 = 1;
/// Marks on each way that want a stake. The story counts as many.
pub const MARKS: usize = 5;
/// Pieces a way is made of, and how far beside the straight one it is looked
/// for.
const PIECES: usize = 24;
const ASIDE: i32 = 18;
const STEP: i32 = 90;
/// The middle of the low way keeps this many steps away from the straight one.
const APART: i32 = 4;

/// What it costs to lead rails over a place: hills cost, water a little.
fn cost(height: i32) -> i32 {
    match height - SEA_LEVEL {
        d if d < 0 => 6 + (-d).min(20) / 2,
        d => (d - 3).max(0) * 2,
    }
}

/// Corners of a way from the first station to the one in the north.
pub fn way(lines: &Lines, which: u8) -> Option<Vec<[i32; 2]>> {
    let home = lines.home()?;
    let north = lines.north()?.pos;
    let (from, to) = ([home[0], home[2]], [north[0], north[2] + PASS]);
    let on = |i: usize, aside: i32| [from[0] + (to[0] - from[0]) * i as i32 / PIECES as i32 + aside * STEP, from[1] + (to[1] - from[1]) * i as i32 / PIECES as i32];
    if which == STRAIGHT {
        return Some((0..=PIECES).map(|i| on(i, 0)).collect());
    }
    let wide = (2 * ASIDE + 1) as usize;
    let seed = lines.of.seed;
    // The cheapest way to every place, piece by piece.
    let far = i32::MAX / 4;
    let mut sums = alloc::vec![far; wide];
    sums[ASIDE as usize] = 0;
    let mut back: Vec<Vec<u8>> = Vec::new();
    for i in 1..=PIECES {
        let mut next = alloc::vec![far; wide];
        let mut came = alloc::vec![0u8; wide];
        for (k, out) in next.iter_mut().enumerate() {
            let aside = k as i32 - ASIDE;
            let middle = (PIECES / 3..=PIECES * 2 / 3).contains(&i);
            if middle && aside.abs() < APART || i == PIECES && aside != 0 {
                continue;
            }
            let [x, z] = on(i, aside);
            let here = (-1..=1).map(|d| cost(wild(seed, x + d * 24, z).height)).sum::<i32>();
            for d in -3i32..=3 {
                let j = k as i32 + d;
                if !(0..wide as i32).contains(&j) {
                    continue;
                }
                let sum = sums[j as usize] + here + d * d * 5;
                if sum < *out {
                    (*out, came[k]) = (sum, j as u8);
                }
            }
        }
        sums = next;
        back.push(came);
    }
    let mut k = ASIDE as usize;
    let mut out = alloc::vec![on(PIECES, 0)];
    for i in (0..PIECES).rev() {
        k = back[i][k] as usize;
        out.push(on(i, k as i32 - ASIDE));
    }
    out.reverse();
    Some(out)
}

/// Where the stakes of a way belong: on dry ground beside it.
pub fn marks(lines: &Lines, which: u8) -> Vec<[i32; 2]> {
    let Some(way) = way(lines, which) else { return Vec::new() };
    let dry = |p: &[i32; 2]| lines.height(p[0], p[1]) > SEA_LEVEL;
    let of = |i: usize| {
        let [x, z] = way[(i + 1) * PIECES / (MARKS + 1)];
        let ring = |r: i32| (0..16).map(move |a| {
            let (s, c) = crate::math::sin_cos(a as f32 * 0.3927);
            [x + (c * (r * 12) as f32) as i32, z + (s * (r * 12) as f32) as i32]
        });
        (0..40).flat_map(ring).find(dry).unwrap_or([x, z])
    };
    (0..MARKS).map(of).collect()
}
