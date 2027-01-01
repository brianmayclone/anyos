//! Lanes of the roads: the line a cart or a walker follows, and which cells of
//! the road its body covers at every step of it.
//!
//! Every field has 4 x 4 cells. The outer ones are narrow: people walk there,
//! close to the houses. The inner ones belong to those who drive.

use alloc::vec::Vec;

use crate::math::*;
use crate::rules::island::{inside, Top, AROUND, SIDE};
use crate::rules::links::{Link, Span};
use crate::rules::{Kind, World};

/// Fields from one step to the next.
pub const GAP: f32 = 0.1;
/// Cells along each side of the world.
pub const CELLS: usize = SIDE as usize * 4;
/// Distance of a lane from the middle of the road.
const DRIVE: f32 = 0.20;
const WALK: f32 = 0.46;
/// Where the cells of a field begin.
const CUTS: [f32; 5] = [0.0, 0.115, 0.5, 0.885, 1.0];

/// How far a body reaches from its middle: ahead, back and to both sides.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Body {
    pub ahead: f32,
    pub back: f32,
    pub side: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Spot {
    /// Above the ground, see `floor`.
    pub at: V3,
    pub turn: f32,
    /// Height of the ground there and how much it goes up ahead.
    pub floor: f32,
    pub rise: f32,
}

#[derive(Clone, Default)]
pub struct Path {
    pub spots: Vec<Spot>,
    cells: Vec<u16>,
    /// Where the cells of each step end, and whether one may wait there.
    ends: Vec<(u32, bool)>,
    /// The step where it is unloaded.
    pub stop: usize,
    /// The fields it leads over.
    pub fields: Vec<[i32; 2]>,
    /// It ends where it began.
    pub round: bool,
    /// On foot, along the kerb.
    pub walk: bool,
    gate: Option<u16>,
}

/// Where a cart waits in the yard, how it is turned there, and whether the
/// road lies in front of the yard.
pub struct Yard {
    pub at: V3,
    pub turn: f32,
    pub open: bool,
    /// From the depot to the road.
    pub out: [i32; 2],
    /// Field below the depot. Who drives in the yard holds it, one at a time.
    pub gate: [i32; 2],
}

pub fn road(world: &World, [x, y]: [i32; 2]) -> bool {
    world.field(x, y).top.road()
}

/// Whether the road goes on over this side of a field.
fn on(world: &World, [x, y]: [i32; 2], side: u8) -> bool {
    let [a, b] = World::neighbour(x, y, side);
    road(world, [a, b]) && world.joins(x, y, side)
}

/// Whether every field of a way is road, or belongs to a link it takes.
pub fn open(world: &World, way: &[[i32; 2]]) -> bool {
    way.iter().all(|f| road(world, *f)) || way.iter().zip(world.on_links(way)).all(|(f, l)| l.is_some() || road(world, *f))
}
/// The same for those on foot, who do not ride on lifts.
pub fn walks(world: &World, way: &[[i32; 2]]) -> bool {
    open(world, way) && !world.on_links(way).iter().flatten().any(|l| l.span == Span::Lift)
}

/// The cells below a body, only those on roads and on the links in `over`.
/// A road below a viaduct belongs to others.
pub fn cover(world: &World, spot: &Spot, body: Body, over: &[([i32; 2], Link)], out: &mut Vec<u16>) {
    let d = [cos(spot.turn), -sin(spot.turn)];
    let c = [spot.at[0] + d[0] * (body.ahead - body.back) / 2.0, spot.at[2] + d[1] * (body.ahead - body.back) / 2.0];
    let half = [(body.ahead + body.back) / 2.0, body.side];
    let reach = [0, 1].map(|k| d[k].abs() * half[0] + d[1 - k].abs() * half[1]);
    let first = [0, 1].map(|k| floor(c[k] - reach[k]) as i32);
    let last = [0, 1].map(|k| floor(c[k] + reach[k]) as i32);
    for y in first[1]..=last[1] {
        for x in first[0]..=last[0] {
            if !inside(x, y) || over.iter().any(|o| o.0 == [x, y]) == road(world, [x, y]) {
                continue;
            }
            for j in 0..4 {
                for i in 0..4 {
                    let (lo, hi) = ([x as f32 + CUTS[i], y as f32 + CUTS[j]], [x as f32 + CUTS[i + 1], y as f32 + CUTS[j + 1]]);
                    let (m, h) = ([(lo[0] + hi[0]) / 2.0 - c[0], (lo[1] + hi[1]) / 2.0 - c[1]], [(hi[0] - lo[0]) / 2.0, (hi[1] - lo[1]) / 2.0]);
                    // Two boxes are apart if one of the four directions parts them.
                    let apart = (0..2).any(|k| m[k].abs() >= reach[k] + h[k])
                        || (m[0] * d[0] + m[1] * d[1]).abs() >= half[0] + d[0].abs() * h[0] + d[1].abs() * h[1]
                        || (m[1] * d[0] - m[0] * d[1]).abs() >= half[1] + d[1].abs() * h[0] + d[0].abs() * h[1];
                    if !apart {
                        out.push(((y as usize * 4 + j) * CELLS + x as usize * 4 + i) as u16);
                    }
                }
            }
        }
    }
}

/// The field of a cell.
pub fn field_of(cell: u16) -> [i32; 2] {
    [(cell as usize % CELLS / 4) as i32, (cell as usize / CELLS / 4) as i32]
}

/// Whether this field is a road that only leads straight on.
fn straight(world: &World, [x, y]: [i32; 2], along_x: bool) -> bool {
    let sides = [0u8, 1, 2, 3].map(|side| on(world, [x, y], side));
    world.field(x, y).top == Top::Road && sides == if along_x { [true, false, true, false] } else { [false, true, false, true] }
}

/// Fields where carts leave a depot or come back, and those beside a junction
/// where they turn. One who waits there would keep out the one it waits for.
fn gates(world: &World) -> Vec<[i32; 2]> {
    let ways = || world.all().filter(|(_, b)| b.kind == Kind::Depot).flat_map(|(_, b)| &b.reach).map(|r| &r.2);
    let beside = |[x, y]: &[i32; 2]| AROUND.iter().map(|d| [x + d[0], y + d[1]]).any(|f| road(world, f) && !straight(world, f, true) && !straight(world, f, false));
    let mut list: Vec<[i32; 2]> = ways().filter_map(|w| w.first().copied()).chain(ways().filter_map(|w| w.last().copied()).filter(beside)).collect();
    list.sort_unstable();
    list.dedup();
    list
}

/// Whether a cart may wait on this cell without being in the way of others.
/// Not at junctions, not where people walk or cross, and not at the `gates`.
fn calm(world: &World, gates: &[[i32; 2]], cell: u16, along_x: bool) -> bool {
    let [x, y] = field_of(cell);
    let (i, j) = (cell as usize % CELLS % 4, cell as usize / CELLS % 4);
    let (i, across, d) = if along_x { (i, j, [1, 0]) } else { (j, i, [0, 1]) };
    let k = match i { 0 => -1, 3 => 1, _ => 0 };
    matches!(across, 1 | 2) && straight(world, [x, y], along_x) && !gates.contains(&[x, y]) && (k == 0 || straight(world, [x + d[0] * k, y + d[1] * k], along_x))
}

/// Whether this cell lies along a house and not at the mouth of a road.
fn kerb(world: &World, cell: u16) -> bool {
    let [x, y] = field_of(cell);
    let (i, j) = (cell as usize % CELLS % 4, cell as usize / CELLS % 4);
    let bare = |k: u8| !on(world, [x, y], k);
    world.field(x, y).top == Top::Road && ((i == 3 && bare(0)) || (j == 3 && bare(1)) || (i == 0 && bare(2)) || (j == 0 && bare(3)))
}

/// The way there on the right side of the road, around, and the way back.
fn lane(world: &World, way: &[[i32; 2]], off: f32, ends: [f32; 2]) -> (Vec<[f32; 2]>, usize) {
    let side = |a: [i32; 2], b: [i32; 2]| [(b[0] - a[0]) as f32, (b[1] - a[1]) as f32];
    let mid = |p: [i32; 2]| [p[0] as f32 + 0.5, p[1] as f32 + 0.5];
    let last = way.len() - 1;
    // On a single field there is no direction yet: take the one of the road.
    let lone = (0..4u8).find(|k| on(world, way[0], *k)).map_or([1.0, 0.0], |k| AROUND[k as usize].map(|v| v as f32));
    let into = |i: usize| if last == 0 { lone } else if i == 0 { side(way[0], way[1]) } else { side(way[i - 1], way[i]) };
    let from = |i: usize| if i < last { side(way[i], way[i + 1]) } else { into(i) };
    let put = |i: usize, sign: f32| {
        let (c, a, b) = (mid(way[i]), into(i), from(i));
        let n = if a == b { [-a[1], a[0]] } else { [-a[1] - b[1], a[0] + b[0]] };
        [c[0] + n[0] * off * sign, c[1] + n[1] * off * sign]
    };
    let shift = |p: [f32; 2], d: [f32; 2], k: f32| [p[0] + d[0] * k, p[1] + d[1] * k];
    let mut list = Vec::with_capacity(way.len() * 2 + 4);
    list.push(shift(put(0, 1.0), into(0), -ends[0]));
    list.extend((1..last).map(|i| put(i, 1.0)));
    let d = from(last);
    list.push(shift(put(last, 1.0), d, -ends[0]));
    let stop = list.len() - 1;
    list.push(shift(put(last, 1.0), d, ends[1]));
    list.push(shift(put(last, -1.0), d, ends[1]));
    list.push(shift(put(last, -1.0), d, -ends[0]));
    list.extend((1..last).rev().map(|i| put(i, -1.0)));
    list.push(shift(put(0, -1.0), into(0), -ends[0]));
    (list, stop)
}

/// Round the corners. Gives points close together, and which of them is
/// nearest to the corner `stop`.
fn soften(line: &[[f32; 2]], cut: f32, stop: usize) -> (Vec<[f32; 2]>, usize) {
    let mut out = Vec::new();
    let mut at = 0;
    for (i, p) in line.iter().enumerate() {
        if i == 0 || i + 1 == line.len() {
            out.push(*p);
        } else {
            let near = |q: [f32; 2]| {
                let l = sqrt((q[0] - p[0]) * (q[0] - p[0]) + (q[1] - p[1]) * (q[1] - p[1])).max(1e-4);
                let k = (cut / l).min(0.5);
                [mix(p[0], q[0], k), mix(p[1], q[1], k)]
            };
            let (a, b) = (near(line[i - 1]), near(line[i + 1]));
            for k in 0..=6 {
                let k = k as f32 / 6.0;
                out.push([0, 1].map(|c| mix(mix(a[c], p[c], k), mix(p[c], b[c], k), k)));
            }
        }
        if i == stop {
            at = out.len() - 1;
        }
    }
    (out, at)
}

impl Path {
    /// From the yard to the end of the way and back.
    pub fn errand(world: &World, way: &[[i32; 2]], yard: &Yard, body: Body) -> Path {
        let (mut line, stop) = lane(world, way, DRIVE, [0.25, 0.05]);
        let home = if yard.open {
            [yard.at[0], yard.at[2]]
        } else {
            // Through a gate at the back, one does not see it inside.
            [way[0][0] as f32 + 0.5 - yard.out[0] as f32 * 1.4, way[0][1] as f32 + 0.5 - yard.out[1] as f32 * 1.4]
        };
        line.insert(0, home);
        line.push(home);
        let over = world.on_links(way);
        let bridge = |p: [i32; 2]| way.iter().zip(&over).any(|(f, l)| *f == p && l.is_some());
        let mut path = Path::along(&line, 0.28, stop + 1, false);
        path.fields = way.to_vec();
        let n = path.spots.len();
        for i in 0..n {
            let away = i.min(n - 1 - i) as f32 * GAP;
            let s = &mut path.spots[i];
            if yard.open && away < 0.6 {
                // Turn out of the row of those who wait, whichever way is shorter.
                let mut d = yard.turn - s.turn;
                d -= PI * floor(d / PI + 0.5);
                s.turn += d * (1.0 - smooth(0.0, 0.6, away));
            }
            let p = [floor(s.at[0]) as i32, floor(s.at[2]) as i32];
            if !road(world, p) && !bridge(p) {
                s.at[1] = 0.12;
            }
        }
        path.gate = Some((yard.gate[1] as usize * 4 * CELLS + yard.gate[0] as usize * 4) as u16);
        path.measure(world, body, None);
        path
    }

    /// A walk there and back for ever, always on the side where the house `home`
    /// stands. So nobody has to cross the road between two junctions. `past`: how
    /// far it goes beyond the middle of the last field.
    pub fn stroll(world: &World, way: &[[i32; 2]], home: u16, past: f32, body: Body) -> Path {
        let (line, stop) = lane(world, way, WALK, [0.3, past]);
        let end = way[way.len() - 1];
        let near = |p: [f32; 2]| {
            let far = |d: &[i32; 2]| { let q = [end[0] as f32 + 0.5 + d[0] as f32 - p[0], end[1] as f32 + 0.5 + d[1] as f32 - p[1]]; q[0] * q[0] + q[1] * q[1] };
            AROUND.iter().filter(|d| world.field(end[0] + d[0], end[1] + d[1]).building == home + 1).map(far).fold(99.0, f32::min)
        };
        // The way there is on the right, the way back on the left.
        let mut line = if near(line[stop + 1]) <= near(line[stop + 2]) + 0.01 {
            line[..=stop + 1].to_vec()
        } else {
            line[stop + 2..].iter().rev().copied().collect()
        };
        line.extend(line.clone().iter().rev().skip(1));
        let mut path = Path::along(&line, 0.05, 0, true);
        path.walk = true;
        path.fields = way.to_vec();
        path.measure(world, body, None);
        path
    }

    /// On foot from one place to another, on the side of the road where the
    /// second one is. Both lines lead from the place to the road.
    pub fn commute(world: &World, from: &[[f32; 2]], way: &[[i32; 2]], to: &[[f32; 2]], body: Body) -> Path {
        let (kerbs, stop) = lane(world, way, WALK, [0.0; 2]);
        let goal = to[to.len() - 1];
        let far = |p: [f32; 2]| (p[0] - goal[0]) * (p[0] - goal[0]) + (p[1] - goal[1]) * (p[1] - goal[1]);
        let mut line = from.to_vec();
        if far(kerbs[stop]) <= far(kerbs[stop + 3]) {
            line.extend_from_slice(&kerbs[..=stop]);
        } else {
            line.extend(kerbs[stop + 3..].iter().rev());
        }
        line.extend(to.iter().rev());
        line.dedup_by(|a, b| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 0.01);
        let mut path = Path::along(&line, 0.05, 0, false);
        path.walk = true;
        path.fields = way.to_vec();
        path.stand(world);
        path.measure(world, body, None);
        path
    }

    /// On the right lane from one place to another. `from` leads to the road,
    /// `to` away from it. Without a road in between `way` is empty.
    pub fn drive(world: &World, from: &[[f32; 2]], way: &[[i32; 2]], to: &[[f32; 2]], body: Body) -> Path {
        let mut line = from.to_vec();
        if !way.is_empty() {
            let (lanes, stop) = lane(world, way, DRIVE, [0.0; 2]);
            line.extend_from_slice(&lanes[..=stop]);
        }
        line.extend_from_slice(to);
        line.dedup_by(|a, b| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 0.01);
        let mut path = Path::along(&line, 0.28, 0, false);
        path.fields = way.to_vec();
        path.stand(world);
        path.measure(world, body, None);
        path.hurry();
        path
    }

    /// Nobody waits on a short piece of road between two turns: there its tail
    /// would be in the way of those who are in its own way.
    fn hurry(&mut self) {
        const SHORT: usize = 13;
        let waits = |p: &Path, i: usize| p.waits(i) && !p.cells(i).is_empty();
        let mut i = 0;
        while i < self.len() {
            let end = (i..self.len()).find(|k| !waits(self, *k)).unwrap_or(self.len());
            if end - i < SHORT {
                self.ends[i..end].iter_mut().for_each(|e| e.1 = false);
            }
            i = end.max(i + 1);
        }
    }

    /// How high the ground is beside the road.
    fn stand(&mut self, world: &World) {
        for s in &mut self.spots {
            let f = [floor(s.at[0]) as i32, floor(s.at[2]) as i32];
            if !road(world, f) {
                s.at[1] = match world.building(world.field(f[0], f[1]).building.wrapping_sub(1)) {
                    Some(b) if b.kind == Kind::Acre => 0.055,
                    Some(_) => 0.1,
                    None => 0.03,
                };
            }
        }
    }

    /// How far along the way these points are, one after the other.
    pub fn posts<'a>(&self, points: impl Iterator<Item = &'a [f32; 2]>) -> Vec<f32> {
        let mut from = 0;
        points.map(|p| {
            let far = |i: &usize| { let s = self.spots[*i].at; (s[0] - p[0]) * (s[0] - p[0]) + (s[2] - p[1]) * (s[2] - p[1]) };
            from = (from..self.spots.len()).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(from);
            from as f32 * GAP
        }).collect()
    }

    /// A drive there and back for ever, like an errand without a yard.
    pub fn tour(world: &World, way: &[[i32; 2]], body: Body) -> Path {
        let (lane, _) = lane(world, way, DRIVE, [0.25, 0.05]);
        // It begins between two corners, so that every one of them is round.
        let mid = [0, 1].map(|c| (lane[0][c] + lane[1][c]) / 2.0);
        let mut line = alloc::vec![mid];
        line.extend_from_slice(&lane[1..]);
        line.extend([lane[0], mid]);
        let mut path = Path::along(&line, 0.28, 0, true);
        path.fields = way.to_vec();
        path.measure(world, body, None);
        path
    }

    fn along(line: &[[f32; 2]], cut: f32, stop: usize, round: bool) -> Path {
        let (dense, stop) = soften(line, cut, stop);
        // The same distance from step to step.
        let (mut points, mut at, mut left) = (Vec::new(), 0, 0.0);
        points.push(dense[0]);
        for (i, w) in dense.windows(2).enumerate() {
            let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
            let long = sqrt(d[0] * d[0] + d[1] * d[1]);
            let mut k = GAP - left;
            while k <= long {
                points.push([w[0][0] + d[0] * k / long, w[0][1] + d[1] * k / long]);
                k += GAP;
            }
            left = long - (k - GAP);
            if i + 1 == stop {
                at = points.len() - 1;
            }
        }
        if !round && left > 0.01 {
            points.extend(dense.last());
        }
        let n = points.len();
        let point = |i: i32| if round { points[i.rem_euclid(n as i32) as usize] } else { points[i.clamp(0, n as i32 - 1) as usize] };
        let mut turn = 0.0;
        let spots = (0..n as i32).map(|i| {
            let (a, b) = (point(i - 1), point(i + 1));
            let d = [b[0] - a[0], b[1] - a[1]];
            if d[0].abs() + d[1].abs() > 0.01 {
                turn = atan2(-d[1], d[0]);
            }
            Spot { at: [points[i as usize][0], 0.024, points[i as usize][1]], turn, floor: 0.0, rise: 0.0 }
        }).collect();
        Path { spots, stop: at, round, ..Path::default() }
    }

    /// Join an open road to the existing right lane at both ends. If the
    /// detour goes back the way we came, round a hairpin onto the other lane.
    pub(super) fn bypass(&self, world: &World, way: &[[i32; 2]], start: usize, b: Spot, body: Body) -> Option<Vec<Spot>> {
        let (mut line, stop) = lane(world, way, DRIVE, [0.0; 2]);
        line.truncate(stop + 1);
        let a = self.spots[start];
        let join = |s: Spot, p: &mut [f32; 2], sign: f32| {
            let d = [cos(s.turn) * sign, -sin(s.turn) * sign];
            let pos = [s.at[0], s.at[2]];
            let q = [p[0] - pos[0], p[1] - pos[1]];
            let back = q[0] * d[0] + q[1] * d[1];
            let across = q[0] * d[1] - q[1] * d[0];
            let mut link = alloc::vec![pos];
            if across.abs() > 0.26 {
                // Turn in the space already free at the barrier.
                let other = [pos[0] + d[1] * across, pos[1] - d[0] * across];
                if back > 0.0 {
                    *p = other;
                } else {
                    link.push(other);
                }
            }
            link
        };
        let mut points = join(a, &mut line[0], 1.0);
        let tail = join(b, &mut line[stop], -1.0);
        points.extend_from_slice(&line);
        points.extend(tail.into_iter().rev());
        points.dedup_by(|a, b| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 0.01);
        let mut path = Path::along(&points, 0.28, 0, false);
        let last = path.len().checked_sub(1)?;
        path.spots[0] = a;
        path.spots[last] = b;
        let mut cells = Vec::new();
        for spot in &path.spots {
            cells.clear();
            cover(world, spot, body, &[], &mut cells);
            if cells.iter().any(|c| { let [x, y] = field_of(*c); world.road_closed(x, y) }) {
                return None;
            }
        }
        Some(path.spots)
    }

    pub(super) fn remeasure(&mut self, world: &World, body: Body) {
        self.measure(world, body, None);
        if !self.round && self.gate.is_none() {
            self.hurry();
        }
    }

    /// The fields on bridges and in tunnels, where roadworks on the ground do not matter.
    pub(super) fn off_ground(&self, world: &World) -> Vec<[i32; 2]> {
        self.fields.iter().zip(world.on_links(&self.fields)).filter_map(|(f, l)| l.map(|_| *f)).collect()
    }

    /// Find the cells below every step. Nobody waits between `busy`.
    fn measure(&mut self, world: &World, body: Body, busy: Option<(usize, usize)>) {
        self.cells.clear();
        self.ends.clear();
        let over: Vec<([i32; 2], Link)> = self.fields.iter().zip(world.on_links(&self.fields)).filter_map(|(f, l)| Some((*f, l?))).collect();
        let link = |x: f32, z: f32| over.iter().find(|o| o.0 == [floor(x) as i32, floor(z) as i32]).map(|o| o.1);
        let height = |x: f32, z: f32| link(x, z).map_or_else(|| world.height_at(x, z), |l| world.link_height(&l, x, z));
        for s in &mut self.spots {
            let d = [cos(s.turn) * 0.3, -sin(s.turn) * 0.3];
            let ends = [1.0, -1.0].map(|k| height(s.at[0] + d[0] * k, s.at[2] + d[1] * k));
            let mid = height(s.at[0], s.at[2]);
            if [1.0, -1.0].iter().any(|k| link(s.at[0] + d[0] * k, s.at[2] + d[1] * k).is_some_and(|l| l.span == Span::Lift)) {
                // The platform of a lift stays level.
                (s.floor, s.rise) = (ends[0].max(ends[1]), 0.0);
                continue;
            }
            // Beside a wall only the place itself counts.
            let even = ends.iter().all(|h| (h - mid).abs() < 0.3);
            (s.floor, s.rise) = if even { ((ends[0] + ends[1]) / 2.0, (ends[0] - ends[1]) / 0.6) } else { (mid, 0.0) };
        }
        let gates = gates(world);
        for (i, s) in self.spots.iter().enumerate() {
            let begin = self.cells.len();
            cover(world, s, body, &over, &mut self.cells);
            // Until its tail has left the yard.
            let near = i.min(self.spots.len() - 1 - i) as f32 * GAP;
            if let Some(gate) = self.gate.filter(|_| s.at[1] > 0.1 || near < 1.0) {
                self.cells.push(gate);
            }
            let mine = &self.cells[begin..];
            let (c, d) = (cos(s.turn).abs(), sin(s.turn).abs());
            let waits = if self.walk {
                mine.iter().all(|c| kerb(world, *c) || over.iter().any(|o| o.0 == field_of(*c)))
            } else {
                mine.is_empty() || (c.min(d) < 0.03 && mine.iter().all(|k| over.iter().any(|o| o.0 == field_of(*k)) || calm(world, &gates, *k, c > d)))
            };
            self.ends.push((self.cells.len() as u32, waits && busy.is_none_or(|b| i < b.0 || i >= b.1)));
        }
    }

    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.spots.len()
    }
    /// The step with this number, also after more than one round.
    fn step(&self, i: usize) -> usize {
        if self.round { i % self.len() } else { i.min(self.len() - 1) }
    }
    pub fn cells(&self, i: usize) -> &[u16] {
        let i = self.step(i);
        let begin = if i == 0 { 0 } else { self.ends[i - 1].0 as usize };
        &self.cells[begin..self.ends[i].0 as usize]
    }
    /// Whether one is in nobody's way there.
    pub fn waits(&self, i: usize) -> bool {
        self.ends[self.step(i)].1
    }
    pub fn at(&self, way: f32) -> Spot {
        let i = (way / GAP) as usize;
        let (a, b) = (self.spots[self.step(i)], self.spots[self.step(i + 1)]);
        let k = (way / GAP - i as f32).clamp(0.0, 1.0);
        let d = b.turn - a.turn;
        Spot { at: mix3(a.at, b.at, k), turn: a.turn + (d - TAU * floor(d / TAU + 0.5)) * k, floor: mix(a.floor, b.floor, k), rise: mix(a.rise, b.rise, k) }
    }
    pub fn bends(&self, i: usize) -> bool {
        let d = self.spots[self.step(i + 1)].turn - self.spots[self.step(i)].turn;
        (d - TAU * floor(d / TAU + 0.5)).abs() > 0.05
    }

    /// The same path, but on the other side of the road for `n` steps from `i`.
    pub fn around(&self, world: &World, i: usize, n: usize, body: Body) -> Option<Path> {
        const SWAY: usize = 8;
        if self.walk || i + n >= self.len() || (i < self.stop && i + n >= self.stop) || !(i..=i + n).all(|k| self.waits(k) && !self.cells(k).is_empty()) {
            return None;
        }
        let d = self.spots[i].turn;
        let (ahead, left) = ([cos(d), -sin(d)], [-sin(d), -cos(d)]);
        let mut spots = self.spots.clone();
        for k in 0..=n {
            let out = |k: usize| smooth(0.0, 1.0, k as f32 / SWAY as f32) * smooth(0.0, 1.0, (n - k.min(n)) as f32 / SWAY as f32) * DRIVE * 2.0;
            let s = &mut spots[i + k];
            s.at = [s.at[0] + left[0] * out(k), s.at[1], s.at[2] + left[1] * out(k)];
            let lean = (out(k + 1) - out(k.saturating_sub(1))) / (2.0 * GAP);
            s.turn = atan2(-(ahead[1] + left[1] * lean), ahead[0] + left[0] * lean);
        }
        let mut path = Path { spots, round: self.round, stop: self.stop, fields: self.fields.clone(), gate: self.gate, ..Path::default() };
        path.measure(world, body, Some((i, i + n)));
        Some(path)
    }
}
