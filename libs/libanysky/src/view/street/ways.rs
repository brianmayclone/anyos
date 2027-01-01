//! Ways on foot from door to field, and where the omnibus helps on them.

use super::*;
use crate::rules::island::{index, inside, SIDE};
use crate::rules::world::Building;
use crate::view::scene::{centre, quarter_matrix};

/// One end of a way: a field of road, and the line that leads there.
#[derive(Clone)]
pub(super) struct End {
    pub field: [i32; 2],
    /// From the place itself up to the road.
    pub line: Vec<[f32; 2]>,
    /// It leads over fields where tractors drive.
    pub over: bool,
}

/// Where the omnibus stops on its way.
#[derive(Clone, Copy)]
pub(super) struct BusStop {
    pub step: usize,
    pub field: [i32; 2],
    /// Where one waits for it, gets in, and walks after getting out.
    pub stand: [f32; 2],
    pub door: [f32; 2],
    pub kerb: [f32; 2],
}

impl BusStop {
    /// Away from the road.
    pub fn turn(&self) -> f32 {
        atan2(-(self.kerb[1] - self.door[1]), self.kerb[0] - self.door[0])
    }
    pub fn end(&self) -> End {
        End { field: self.field, line: vec![self.stand, self.kerb], over: false }
    }
}

/// No way leads there.
pub(super) const FAR: u16 = u16::MAX;

/// How many fields of road it is from everywhere to here.
pub(super) fn flood(world: &World, here: [i32; 2], most: u16) -> Vec<u16> {
    let mut far = vec![FAR; (SIDE * SIDE) as usize];
    if !inside(here[0], here[1]) || !road(world, here) || world.road_closed(here[0], here[1]) {
        return far;
    }
    far[index(here[0], here[1])] = 1;
    let mut list = vec![here];
    let mut i = 0;
    while let Some(&[x, y]) = list.get(i) {
        i += 1;
        let next = far[index(x, y)] + 1;
        for side in 0..4u8 {
            let f = World::neighbour(x, y, side);
            if next <= most && inside(f[0], f[1]) && road(world, f) && world.joins(x, y, side) && far[index(f[0], f[1])] == FAR && !world.road_closed(f[0], f[1]) {
                far[index(f[0], f[1])] = next;
                list.push(f);
            }
        }
    }
    far
}

/// The shortest way to where `far` begins. It goes straight on if it can.
pub(super) fn route(world: &World, far: &[u16], from: [i32; 2]) -> Option<Vec<[i32; 2]>> {
    let at = |f: [i32; 2]| if inside(f[0], f[1]) && road(world, f) { far[index(f[0], f[1])] } else { FAR };
    let mut left = at(from);
    if left == FAR {
        return None;
    }
    let (mut way, mut old) = (vec![from], 0);
    while left > 1 {
        let [x, y] = way[way.len() - 1];
        let side = (0..4).map(|k| (old + k) % 4).find(|k| at([x + AROUND[*k][0], y + AROUND[*k][1]]) == left - 1 && world.joins(x, y, *k as u8))?;
        way.push([x + AROUND[side][0], y + AROUND[side][1]]);
        (old, left) = (side, left - 1);
    }
    Some(way)
}

/// The fields of road around a building.
pub(super) fn beside<'a>(world: &'a World, b: &'a Building) -> impl Iterator<Item = [i32; 2]> + 'a {
    b.around().map(|a| a.0).filter(|f| road(world, *f))
}

/// From the middle of a building to the middle of a field.
fn off(b: &Building, f: [i32; 2]) -> [f32; 2] {
    let m = centre(b);
    [f[0] as f32 + 0.5 - m[0], f[1] as f32 + 0.5 - m[2]]
}

/// Whether this field lies before the door.
pub(super) fn in_front(b: &Building, f: [i32; 2]) -> bool {
    let (d, o) = (direction(&quarter_matrix(b.turn), [0.0, 0.0, 1.0]), off(b, f));
    let half = b.size().map(|v| v as f32 / 2.0);
    d[0] * o[0] + d[2] * o[1] > half[0].min(half[1])
}

/// The corners of a field for those on foot. The fence is open there, and the
/// tractor does not turn so far outside.
const CORNER: [f32; 2] = [1.65, 1.85];
/// Nobody goes over more fields than this, counted along their sides.
const ACROSS: f32 = 60.0;

/// A way on to a field: the road where it begins, the line from the field
/// itself to that road, maybe across other fields, and which ones those are.
pub(super) struct Access {
    pub road: [i32; 2],
    pub line: Vec<[f32; 2]>,
    pub over: Vec<u16>,
}

/// How one gets from corner to corner to one of the fields. Fields that lie
/// side by side need only one road between them.
pub(super) struct Net<'a> {
    fields: Vec<(u16, &'a Building)>,
    corner: [f32; 2],
    /// How far it is from each corner, and the next one on the way.
    list: Vec<(f32, usize, bool)>,
}

fn side(k: usize) -> [f32; 2] {
    [if k % 2 == 0 { -1.0 } else { 1.0 }, if k % 4 < 2 { -1.0 } else { 1.0 }]
}

fn apart(a: [f32; 2], b: [f32; 2]) -> f32 {
    sqrt((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1]))
}

/// Search the ways to this field from all around it.
pub(super) fn spread(world: &World, acre: u16, corner: [f32; 2]) -> Net<'_> {
    let fields: Vec<(u16, &Building)> = world.all().filter(|(_, b)| b.kind == Kind::Acre).collect();
    let mut net = Net { list: vec![(f32::INFINITY, usize::MAX, false); fields.len() * 4], fields, corner };
    if let Some(first) = net.fields.iter().position(|f| f.0 == acre) {
        net.list[first * 4..first * 4 + 4].iter_mut().for_each(|l| l.0 = 0.0);
    }
    while let Some(at) = (0..net.list.len()).filter(|i| !net.list[*i].2 && net.list[*i].0 < ACROSS).min_by(|a, b| net.list[*a].0.total_cmp(&net.list[*b].0)) {
        net.list[at].2 = true;
        let (far, i, k) = (net.list[at].0, at / 4, at % 4);
        let (here, b) = (net.corner(at), net.fields[i].1);
        let touch = |c: &Building| {
            let (p, q) = (b.size(), c.size());
            let d = [(c.x - b.x - p[0]).max(b.x - c.x - q[0]), (c.y - b.y - p[1]).max(b.y - c.y - q[1])];
            d[0].max(d[1]) == 0 && d[0].min(d[1]) < 0
        };
        for next in 0..net.list.len() {
            let (j, l) = (next / 4, next % 4);
            let long = apart(here, net.corner(next));
            let goes = if i == j { k ^ l == 1 || k ^ l == 2 } else { long < 1.9 && touch(net.fields[j].1) };
            // Where the tractor turns one may have to wait.
            let cost = far + long + if i == j && k ^ l == 2 { 3.0 } else { 0.0 };
            if goes && !net.list[next].2 && cost < net.list[next].0 {
                (net.list[next].0, net.list[next].1) = (cost, at);
            }
        }
    }
    net
}

impl Net<'_> {
    fn corner(&self, at: usize) -> [f32; 2] {
        let (m, s) = (centre(self.fields[at / 4].1), side(at));
        [m[0] + s[0] * self.corner[0], m[2] + s[1] * self.corner[1]]
    }

    /// From this corner to the field.
    fn line(&self, mut at: usize) -> (Vec<[f32; 2]>, Vec<u16>) {
        let (mut line, mut over) = (Vec::new(), Vec::new());
        while at != usize::MAX {
            line.push(self.corner(at));
            let n = self.fields[at / 4].0;
            if !over.contains(&n) {
                over.push(n);
            }
            at = self.list[at].1;
        }
        (line, over)
    }

    /// The ways from the corners of another field.
    pub fn from_field(&self, acre: u16) -> Vec<(Vec<[f32; 2]>, Vec<u16>)> {
        let Some(i) = self.fields.iter().position(|f| f.0 == acre) else { return Vec::new() };
        (i * 4..i * 4 + 4).filter(|at| self.list[*at].2).map(|at| self.line(at)).collect()
    }

    /// All ways from a road, the shortest first.
    pub fn accesses(&self, world: &World) -> Vec<Access> {
        let mut out: Vec<(f32, Access)> = Vec::new();
        for at in (0..self.list.len()).filter(|i| self.list[*i].2) {
            let (b, s) = (self.fields[at / 4].1, side(at));
            for f in beside(world, b) {
                let o = off(b, f);
                if o[0] * s[0] < 0.0 || o[1] * s[1] < 0.0 {
                    continue;
                }
                let (mut line, over) = self.line(at);
                line.reverse();
                // Rather where the fence is open.
                let across = if o[1].abs() > b.size()[1] as f32 / 2.0 { o[0] } else { o[1] };
                let miss = (across.abs() - 1.5).abs() * 4.0;
                out.push((self.list[at].0 + apart(line[line.len() - 1], [f[0] as f32 + 0.5, f[1] as f32 + 0.5]) + miss, Access { road: f, line, over }));
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.into_iter().map(|a| a.1).collect()
    }
}

/// The same on foot, along the kerb to the gap in the fence.
pub(super) fn accesses(world: &World, acre: u16) -> Vec<Access> {
    let mut all = spread(world, acre, CORNER).accesses(world);
    for a in &mut all {
        let Some(b) = a.over.first().and_then(|n| world.building(*n)) else { continue };
        let (m, last) = (centre(b), a.line[a.line.len() - 1]);
        let s = [last[0] - m[0], last[1] - m[2]].map(|v| if v < 0.0 { -1.0 } else { 1.0 });
        let gap = if off(b, a.road)[1].abs() > b.size()[1] as f32 / 2.0 { [s[0] * CORNER[0], s[1] * 2.04] } else { [s[0] * 2.04, s[1] * CORNER[0]] };
        a.line.push([m[0] + gap[0], m[2] + gap[1]]);
    }
    all
}

/// From inside a house, behind its door at `[x, z]`, out to the pavement and
/// along it to the road. `room`: how wide one is, in tenths of a field.
pub(super) fn doorstep(b: &Building, [x, z]: [f32; 2], room: f32, f: [i32; 2]) -> Vec<[f32; 2]> {
    let (m, turn) = (centre(b), quarter_matrix(b.turn));
    let put = |x: f32, z: f32| { let p = direction(&turn, [x, 0.0, z]); [p[0], p[2]] };
    let half = b.size().map(|v| v as f32 / 2.0 - 0.1 * room);
    // Onto the pavement in front, and where it is nearest to the road.
    let (inside, front) = (put(x, z), put(x, 9.0));
    let front = [0, 1].map(|k| front[k].clamp(-half[k], half[k]));
    let front = if front[0].abs() >= half[0] { [front[0], inside[1]] } else { [inside[0], front[1]] };
    let goal = off(b, f);
    let goal = [0, 1].map(|k| goal[k].clamp(-half[k], half[k]));
    // All the way around in four parts, one for each side.
    let place = |p: [f32; 2]| {
        let along = |v: f32, h: f32| (v / h + 1.0) / 2.0;
        if p[0] >= half[0] { along(p[1], half[1]) } else if p[1] >= half[1] { 1.0 + along(-p[0], half[0]) } else if p[0] <= -half[0] { 2.0 + along(-p[1], half[1]) } else { 3.0 + along(p[0], half[0]) }
    };
    let corner = |k: i32| [[half[0], -half[1]], [half[0], half[1]], [-half[0], half[1]], [-half[0], -half[1]]][k.rem_euclid(4) as usize];
    let (a, b) = (place(front), place(goal));
    let ahead = b - a - 4.0 * floor((b - a) / 4.0);
    let mut line = vec![inside, front];
    if ahead <= 2.0 {
        line.extend((floor(a) as i32 + 1..).take_while(|k| (*k as f32) < a + ahead - 0.01).map(corner));
    } else {
        line.extend((0..).map(|k| floor(a - 0.001) as i32 - k).take_while(|k| *k as f32 > a + ahead - 4.0 + 0.01).map(corner));
    }
    line.push(goal);
    line.dedup_by(|a, b| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 0.02);
    line.iter().map(|p| [p[0] + m[0], p[1] + m[2]]).collect()
}

/// Which omnibus helps on the way, where one gets in and out, and whether one
/// gets there in time and without a long wait if one sets out now. `first`:
/// seconds until one is on the road. `beside`: how far from the middle of the
/// stop one waits. Nothing if it is as good to walk.
pub(super) fn bus_stops(world: &World, movers: &[Mover], from: &End, to: &End, first: f32, beside: f32) -> Option<(u16, [BusStop; 2], bool)> {
    let (near, left) = (flood(world, from.field, FAR - 1), flood(world, to.field, FAR - 1));
    let direct = near[index(to.field[0], to.field[1])];
    let mut best: Option<(f32, u16, [BusStop; 2], bool)> = None;
    for bus in movers.iter().filter(|m| m.out && matches!(m.who, Who::Bus(_))) {
        let Some(path) = &bus.path else { continue };
        let stops: Vec<BusStop> = (0..path.len()).filter_map(|step| {
            let s = path.spots[step];
            let field = [floor(s.at[0]) as i32, floor(s.at[2]) as i32];
            let ahead = (s.at[0] - field[0] as f32 - 0.5) * cos(s.turn) - (s.at[2] - field[1] as f32 - 0.5) * sin(s.turn);
            let right = |far: f32| [s.at[0] + sin(s.turn) * far, s.at[2] + cos(s.turn) * far];
            let stand = |s: Spot, by: f32| { let p = right(0.40); [p[0] + cos(s.turn) * by, p[1] - sin(s.turn) * by] };
            (ahead.abs() <= GAP / 2.0 && path.waits(step)).then(|| BusStop { step, field, stand: stand(s, beside), door: right(0.20), kerb: right(0.26) })
        }).collect();
        for a in &stops {
            for b in &stops {
                let (walk, rest) = (near[index(a.field[0], a.field[1])], left[index(b.field[0], b.field[1])]);
                let ride = ((b.step + path.len() - a.step) % path.len()) as f32 * GAP;
                if walk == FAR || rest == FAR || ride < 4.0 || f32::from(walk) + f32::from(rest) > 0.75 * f32::from(direct) {
                    continue;
                }
                let cost = f32::from(walk) + f32::from(rest) + ride * 0.5;
                if best.as_ref().is_some_and(|b| b.0 <= cost) {
                    continue;
                }
                let way = a.step as f32 * GAP - bus.way;
                let all = path.len() as f32 * GAP;
                // On crossings it drives faster, so it may come a little sooner.
                let comes = (way - all * floor(way / all)) / 0.85;
                let there = first + f32::from(walk) / 0.45 + 3.0;
                best = Some((cost, bus.id, [*a, *b], comes > there && comes < there + 45.0));
            }
        }
    }
    best.map(|b| (b.1, b.2, b.3))
}
