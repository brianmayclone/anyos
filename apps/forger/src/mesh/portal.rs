//! The wall around the mouth of a tunnel. It holds the hill above the cutting
//! and carries an arch of cut stones.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::masonry::Mason;
use super::tunnel::{BOW, SPRING};
use crate::block;
use crate::land::line::bore::Bore;
use crate::math::*;
use crate::world::World;

/// Half the width of the part with the arch. The wings begin beyond.
const HALF: i32 = 5;
const EDGE: f32 = HALF as f32 + 0.5;
/// How far the wall, cut stones and ledges stand in front of the hill. People
/// keep further away from blocks than that.
const WALL: f32 = 0.16;
const CUT: f32 = 0.24;
const LEDGE: f32 = 0.32;
/// Behind the edge of the hill, where nothing but its top is seen.
const BACK: f32 = -0.4;
/// Height of the ledge above the arch.
const BAND: f32 = SPRING + BOW + 1.1;
const JOINT: f32 = 0.014;
const RUBBLE: block::Id = block::COBBLESTONE;
const ASHLAR: block::Id = block::STONE;

/// Heights of the land as it was made. The stones of one mouth ask for the
/// same few columns hundreds of times, and each takes much reckoning.
pub struct Heights<'a> {
    world: &'a World,
    known: RefCell<BTreeMap<[i32; 2], i32>>,
}

impl<'a> Heights<'a> {
    pub fn new(world: &'a World) -> Self {
        Self { world, known: RefCell::default() }
    }

    fn at(&self, [x, z]: [i32; 2]) -> i32 {
        *self.known.borrow_mut().entry([x, z]).or_insert_with(|| self.world.lines.height(x, z))
    }
}

/// A mouth, seen from one column of the hill right behind it.
struct Mouth<'a> {
    world: &'a World,
    heights: &'a Heights<'a>,
    at: [i32; 2],
    /// Directions out of the hill and along its face.
    out: [i32; 2],
    side: [i32; 2],
    y: i32,
}

impl Mouth<'_> {
    fn column(&self, out: i32, side: i32) -> [i32; 2] {
        [0, 1].map(|k| self.at[k] + self.out[k] * out + self.side[k] * side)
    }

    /// Height of the land above the floor of the tunnel, as it was made.
    fn land(&self, out: i32, side: i32) -> f32 {
        (self.heights.at(self.column(out, side)) - self.y) as f32
    }

    /// The same between two columns, `half` steps to the side.
    fn edge(&self, out: i32, half: i32) -> f32 {
        let near = half.div_euclid(2);
        (self.land(out, near) + self.land(out, near + half.rem_euclid(2))) * 0.5
    }

    /// Whether nobody has dug there. The wall also closes caves.
    fn holds(&self, side: i32, up: i32) -> bool {
        let [x, z] = self.column(0, side);
        self.world.modifications.get(&(x, self.y + 1 + up, z)).is_none_or(|id| block::is_solid(*id))
    }
}

pub fn build(heights: &Heights, [x, z]: [i32; 2], bore: &Bore, out: &mut Vec<f32>) {
    for end in 0..2 {
        if !bore.mouth[end] {
            continue;
        }
        let way = [[0, -1], [1, 0], [0, 1], [-1, 0]][(bore.ahead + if end == 1 { 0 } else { 2 }) % 4];
        let mouth = Mouth { world: heights.world, heights, at: [x, z], out: way, side: [-way[1], way[0]], y: bore.y };
        let [ox, oz] = way.map(|n| n as f32);
        let mut mason = Mason { to: out, at: [x as f32 + 0.5 + ox * 0.5, bore.y as f32 + 1.0, z as f32 + 0.5 + oz * 0.5], out: [ox, oz], deep: false };
        if bore.beside == 0 {
            // Whoever digs beside the arch takes it down.
            let whole = (-2..=2).all(|s| mouth.holds(s, 4)) && [-2, 2].iter().all(|s| mouth.holds(*s, 0) && mouth.holds(*s, 3));
            if whole {
                head(&mouth, &mut mason);
            }
        } else if bore.beside.abs() > HALF {
            wing(&mouth, &mut mason);
        }
    }
}

/// How high the wall with the arch stands above the floor.
fn crest(mouth: &Mouth) -> f32 {
    let land = (-2..=2).map(|s| mouth.land(0, s)).fold(0.0, f32::max);
    (land + 0.45).clamp(BAND + 0.9, 8.9)
}

fn rect(side: [f32; 2], up: [f32; 2]) -> [[f32; 2]; 4] {
    [[side[0], up[0]], [side[1], up[0]], [side[1], up[1]], [side[0], up[1]]]
}

fn head(mouth: &Mouth, mason: &mut Mason) {
    let all = |_| true;
    let top = crest(mouth);
    let foot = (-HALF..=HALF).map(|s| mouth.land(1, s)).fold(0.0, f32::min).max(-8.0) - 0.6;
    for s in [-1.0f32, 1.0] {
        let beside = |a: f32, b: f32| if s < 0.0 { [-b, -a] } else { [a, b] };
        mason.front(WALL, true, &rect(beside(BOW, EDGE), [foot, top]), RUBBLE, all);
        mason.flat(1, s * EDGE, s > 0.0, &rect([BACK, WALL], [foot, top]), RUBBLE, all);
        // A niche for a lamp may be right behind it.
        mason.front(0.0, false, &rect(beside(BOW, BOW + 1.0), [0.0, SPRING + BOW]), ASHLAR, all);
        // Stones along both sides of the opening, long and short in turn.
        for k in 0..5 {
            let long = if k % 2 == 0 { 0.95 } else { 0.62 };
            let [from, to] = beside(BOW, BOW + long);
            mason.stone([0.0, from, k as f32 * 0.5 + JOINT], [CUT, to, (k + 1) as f32 * 0.5 - JOINT], ASHLAR);
        }
        // A pillar at the end carries the ledge. No joint goes through it.
        let core = beside(EDGE - 0.7, EDGE + 0.04);
        mason.deep = true;
        mason.stone([BACK + 0.02, core[0], foot], [LEDGE - 0.07, core[1], top], ASHLAR);
        mason.deep = false;
        let rows = floor((top - foot) / 0.6);
        let high = (top - foot) / rows as f32;
        for k in 0..rows {
            let [from, to] = beside(EDGE - if k % 2 == 0 { 0.95 } else { 0.72 }, EDGE + 0.06);
            mason.stone([BACK, from, foot + k as f32 * high + JOINT], [LEDGE - 0.04, to, foot + (k + 1) as f32 * high - JOINT], ASHLAR);
        }
    }
    // Above the arch, in strips that end on it.
    const STRIPS: usize = 12;
    let bow = |i: usize| {
        let (s, c) = sin_cos(core::f32::consts::PI * (1.0 - i as f32 / STRIPS as f32));
        [c * BOW, SPRING + s * BOW]
    };
    for i in 0..STRIPS {
        let (a, b) = (bow(i), bow(i + 1));
        mason.front(WALL, true, &[a, b, [b[0], top], [a[0], top]], RUBBLE, all);
    }
    const STONES: usize = 13;
    mason.deep = true;
    mason.arch(STRIPS, SPRING, [BOW + 0.01, BOW + 0.56], CUT - 0.03, ASHLAR);
    mason.deep = false;
    for i in 0..STONES {
        let angle = |i: usize| core::f32::consts::PI * i as f32 / STONES as f32;
        let ends = [angle(i) + 0.008, angle(i + 1) - 0.008];
        if i == STONES / 2 {
            mason.wedge(SPRING, ends, [BOW - 0.06, BOW + 1.0], [0.0, LEDGE + 0.06], ASHLAR);
        } else {
            mason.wedge(SPRING, ends, [BOW, BOW + if i % 2 == 0 { 0.68 } else { 0.58 }], [0.0, CUT], ASHLAR);
        }
    }
    // A ledge, and the wall above it as seen from the hill.
    mason.stone([0.0, -EDGE + 1.0, BAND], [LEDGE, EDGE - 1.0, BAND + 0.24], ASHLAR);
    let land = (-HALF..=HALF).map(|s| mouth.land(0, s)).fold(f32::MAX, f32::min);
    let behind = land.min(top) - 1.0;
    for (from, to, low) in [(-EDGE, -2.0, behind), (-2.0, 2.0, behind.max(SPRING + BOW + 0.6)), (2.0, EDGE, behind)] {
        mason.front(BACK, false, &rect([from, to], [low, top]), RUBBLE, all);
    }
    mason.deep = true;
    mason.stone([BACK - 0.05, -EDGE - 0.07, top], [LEDGE + 0.05, EDGE + 0.07, top + 0.23], ASHLAR);
    mason.deep = false;
    let slabs = 10;
    let wide = (2.0 * EDGE + 0.2) / slabs as f32;
    for k in 0..slabs {
        let from = -EDGE - 0.1 + k as f32 * wide;
        mason.stone([BACK - 0.08, from + JOINT, top], [LEDGE + 0.08, from + wide - JOINT, top + 0.26], ASHLAR);
    }
}

/// One block of the wall that holds the hill beside, as high as the land.
fn wing(mouth: &Mouth, mason: &mut Mason) {
    const OVER: f32 = 0.3;
    let hill = [mouth.edge(0, -1), mouth.edge(0, 1)];
    let ground = [mouth.edge(1, -1), mouth.edge(1, 1)];
    if (0..2).all(|i| hill[i] - ground[i] < 0.8) {
        return;
    }
    let most = crest(mouth);
    let top = hill.map(|h| (h + OVER).min(most));
    let foot = ground[0].min(ground[1]) - 1.5;
    mason.front(WALL, true, &[[-0.5, foot], [0.5, foot], [0.5, top[1]], [-0.5, top[0]]], RUBBLE, |row| row as f32 >= hill[0].min(hill[1]) - 1.0 || mouth.holds(0, row));
    // Slabs that follow the land.
    let slab = |s: f32, up: f32| [s, top[0] + (top[1] - top[0]) * (s + 0.5) + up];
    let (a, b) = (-0.5 + JOINT, 0.5 - JOINT);
    let face = [slab(a, -0.05), slab(b, -0.05), slab(b, 0.17), slab(a, 0.17)];
    mason.front(LEDGE, true, &face, ASHLAR, |_| true);
    mason.front(BACK, false, &[slab(a, -OVER - 0.4), slab(b, -OVER - 0.4), slab(b, 0.17), slab(a, 0.17)], ASHLAR, |_| true);
    mason.slope([BACK, LEDGE], [a, b], [face[3][1], face[2][1]], true, ASHLAR);
    mason.slope([WALL, LEDGE], [a, b], [face[0][1], face[1][1]], false, ASHLAR);
}
