//! Everyday life beside the roads: people who work on the fields, sweep in
//! front of their door, sit on the bench after work, drink, tinker and look at
//! the stars. It is only for the eye. Everything follows from the clock of the
//! world, so nothing of it is kept or saved.

use alloc::vec::Vec;

use super::models::Looker;
use super::motion::{flame, Age, Deed, Pose, PACE};
use super::scene::{middle, quarter_matrix, Painter, REACH};
use super::shape::*;
use super::sprites::Sprites;
use super::street::{on_field, Hand};
use super::traffic::talk;
use super::actors;
use crate::math::*;
use crate::rules::world::Building;
use crate::rules::{weather, Kind, World};

/// Somebody at this moment.
pub struct Somebody {
    pub at: V3,
    pub turn: f32,
    pub level: u8,
    pub n: u32,
    pub pose: Pose,
}

/// Milliseconds somebody is in front of a house before the next one comes.
const SLOT: u64 = 48_000;
/// The bench of a small house: its middle, and where one sits down.
const BENCH: f32 = 0.33;
const SEAT: f32 = 0.815;
/// The pavement in front of a house.
const FRONT: f32 = 0.90;

pub fn bench(s: &mut Shape) {
    s.paint(WOOD).block([BENCH, 0.182, SEAT - 0.048], [0.40, 0.014, 0.100]);
    s.paint(IRON);
    for x in [-0.16, 0.16] {
        s.block([BENCH + x, 0.1, SEAT - 0.048], [0.018, 0.082, 0.080]);
    }
}

/// A walk with rests: from when to when one is at which place.
struct Walk<'a>(&'a [(f32, f32, [f32; 2])]);

impl Walk<'_> {
    fn at(&self, u: f32) -> [f32; 2] {
        let mut here = self.0[0].2;
        for w in self.0.windows(2) {
            let ((_, leave, a), (come, _, b)) = (w[0], w[1]);
            if u < leave {
                return here;
            }
            let k = smooth(leave, come.max(leave + 0.01), u);
            here = [mix(a[0], b[0], k), mix(a[1], b[1], k)];
        }
        here
    }
    /// The way gone until then.
    fn gone(&self, u: f32) -> f32 {
        self.0.windows(2).map(|w| smooth(w[0].1, w[1].0.max(w[0].1 + 0.01), u) * far(w[0].2, w[1].2)).sum()
    }
    /// Place, direction and legs. Who rests looks towards `face`.
    fn pose(&self, u: f32, face: f32, tall: f32) -> ([f32; 2], f32, f32) {
        let (a, b) = (self.at(u - 0.2), self.at(u + 0.2));
        let d = [b[0] - a[0] + 0.02 * cos(face), b[1] - a[1] - 0.02 * sin(face)];
        let speed = (self.gone(u + 0.1) - self.gone(u - 0.1)) / 0.2;
        (self.at(u), atan2(-d[1], d[0]), if speed > 0.015 { self.gone(u) * PACE / tall + 0.001 } else { 0.0 })
    }
}

fn far(a: [f32; 2], b: [f32; 2]) -> f32 {
    sqrt((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1]))
}

/// Directions on a plot: to its front, and to its back.
const OUT: f32 = -PI / 2.0;
const IN: f32 = PI / 2.0;

/// Who is at this building, and what they do. `hands` work on the fields.
pub fn at(world: &World, hands: &[Hand], n: u16, b: &Building) -> Vec<Somebody> {
    let mut out = Vec::new();
    if b.kind == Kind::Acre {
        field(world, hands, n, b, &mut out);
    }
    // Nobody stays outside in a storm. From the fields they walk home.
    if world.storm > 0 {
        return out;
    }
    match b.kind {
        Kind::House if b.people > 0 && b.raise.is_none() => home(world, n, b, &mut out),
        Kind::Tavern => {
            let t = seconds(world);
            let guests = [([-0.17, 0.70], 0.0, 1u8, 31u32), ([0.27, 0.74], PI, 2, 48), ([0.62, 0.86], IN, 1, 65)];
            for (i, (p, turn, level, who)) in guests.into_iter().enumerate() {
                // A word, a sip, another word.
                let sip = i == 2 || hash(u32::from(n) ^ floor(t / 9.1 + i as f32 * 0.37) as u32 * 31 + i as u32) % 5 < 2;
                let deed = if sip { Deed::Drink } else { talk(i == 0, u32::from(n) * 77, t) };
                put(world, &mut out, b, p, turn, level, who, Pose { deed, time: t, ..Pose::STILL });
            }
        }
        Kind::Makerspace => {
            let t = seconds(world);
            put(world, &mut out, b, [-0.55, -0.15], IN, 2, 41, Pose { deed: Deed::Tinker, time: t, ..Pose::STILL });
            put(world, &mut out, b, [0.22, 0.76], IN, 1, 12, Pose { deed: Deed::Tinker, time: t, ..Pose::STILL });
        }
        Kind::School | Kind::Kindergarten if world.now % weather::DAY < weather::DAY / 4 && world.opened(n) => {
            schoolyard(world, n, b, &mut out);
        }
        Kind::Observatory if world.opened(n) => stars(world, n, b, &mut out),
        _ => {}
    }
    out
}

fn seconds(world: &World) -> f32 {
    (world.now % 3_600_000) as f32 / 1000.0
}

/// Put somebody on the plot of a building.
fn put(world: &World, out: &mut Vec<Somebody>, b: &Building, p: [f32; 2], turn: f32, level: u8, n: u32, pose: Pose) {
    let m = mul(&moved(middle(world, b)), &quarter_matrix(b.turn));
    out.push(Somebody { at: point(&m, [p[0], 0.1, p[1]]), turn: turn - f32::from(b.turn) * PI / 2.0, level, n, pose });
}

/// The part of the day when this slot of a building began, which one it is and
/// how many seconds have passed since then.
fn slot(world: &World, h: u32) -> (f32, u32, f32) {
    let now = world.now + u64::from(h % SLOT as u32);
    let (k, past) = (now / SLOT, now % SLOT);
    let part = (world.now.saturating_sub(past) % weather::DAY) as f32 / weather::DAY as f32;
    (part, hash(h ^ k as u32), past as f32 / 1000.0)
}

/// Where the door of a house is, from its middle.
pub(super) fn door(level: u8) -> [f32; 2] {
    match level {
        0 | 1 => [-0.25, 0.58],
        2 => [-0.46, 0.65],
        3 => [-0.50, 0.70],
        _ => [0.0, 0.78],
    }
}

/// In front of a house: somebody sweeps, two talk at the door, and in the
/// evening they sit on the bench.
fn home(world: &World, n: u16, b: &Building, out: &mut Vec<Somebody>) {
    const ALL: f32 = SLOT as f32 / 1000.0;
    let (part, h, u) = slot(world, hash(u32::from(n) * 977 + 3));
    let [x, z] = door(b.level);
    let inside = [x, z - 0.06];
    let t = seconds(world);
    let chance = unit(hash(h ^ 1));
    let evening = (0.40..0.62).contains(&part);
    let who = |k: u32| { let n = hash(h ^ (k + 40)); (n, actors::height(n, actors::age(n))) };
    if evening && b.level <= 2 && chance < 0.75 {
        // One after the other, each on a side of the bench.
        for k in 0..1 + h % 2 {
            let (n, tall) = who(k);
            let (late, seat) = (k as f32 * 3.5, BENCH + 0.10 - 0.20 * k as f32);
            let u = u - late;
            let (sit, rise) = (7.0, ALL - 15.0);
            let way = Walk(&[(0.0, 0.0, inside), (2.0, 2.0, [x, FRONT]), (5.5, 5.5, [seat, FRONT]), (sit, rise, [seat, SEAT]), (rise + 1.5, rise + 1.5, [seat, FRONT]), (rise + 5.0, rise + 5.0, [x, FRONT]), (rise + 7.0, rise + 7.0, inside)]);
            let down = smooth(sit, sit + 1.0, u) * (1.0 - smooth(rise - 1.0, rise, u));
            if u <= 0.0 || u >= rise + 7.0 {
                continue;
            }
            // Backwards down to the seat, not round about.
            let (p, turn, step) = way.pose(u, OUT, tall);
            let turn = if u > 5.5 && u < rise + 1.5 { OUT } else { turn };
            put(world, out, b, p, turn, b.level, n, Pose { deed: if down > 0.0 { Deed::Sit(down) } else { Deed::Free }, step, time: t, age: actors::age(n), lantern: false });
        }
    } else if (0.02..0.36).contains(&part) && chance < 0.30 {
        let n = who(0).0;
        let tall = actors::height(n, Age::Grown);
        let end = if b.level <= 2 { x + 0.55 } else { x + 0.45 };
        let way = Walk(&[(0.0, 0.0, inside), (2.2, 2.6, [x, FRONT]), (ALL / 2.0 - 1.0, ALL / 2.0, [end, FRONT]), (ALL - 3.0, ALL - 2.6, [x, FRONT]), (ALL - 0.4, ALL, inside)]);
        let (p, turn, step) = way.pose(u, if u < ALL / 2.0 { 0.0 } else { PI }, tall);
        let deed = if u > 2.4 && u < ALL - 2.8 { Deed::Sweep } else { Deed::Free };
        if u < ALL - 0.4 {
            put(world, out, b, p, turn, b.level, n, Pose { deed, step, time: t, ..Pose::STILL });
        }
    } else if (0.02..0.62).contains(&part) && chance < 0.55 {
        // Two people who live here have something to say at the door.
        for k in 0..2 {
            let (n, tall) = who(k);
            let u = u - k as f32 * 1.6;
            let end = ALL - 6.0;
            let goal = if k == 0 { [x + 0.20, 0.88] } else { [x - 0.13, 0.91] };
            let way = Walk(&[(0.0, 0.0, inside), (1.6, 1.6, [x, 0.84]), (2.6, end, goal), (end + 1.0, end + 1.0, [x, 0.84]), (end + 2.6, end + 2.6, inside)]);
            if u <= 0.0 || u >= end + 2.6 {
                continue;
            }
            let (p, turn, step) = way.pose(u, if k == 0 { PI } else { 0.0 }, tall);
            let deed = if u > 4.3 && u < end - 1.6 { talk(k == 0, h, t) } else { Deed::Free };
            put(world, out, b, p, turn, b.level, n, Pose { deed, step, time: t, age: actors::age(n), lantern: false });
        }
    }
}

/// Two classmates compare notes beside the front steps during the morning break.
fn schoolyard(world: &World, n: u16, b: &Building, out: &mut Vec<Somebody>) {
    let t = seconds(world);
    let school = b.kind == Kind::School;
    let Some((home, h)) = world.all().find(|(i, h)| {
        let e = h.education;
        if e.children == 0 || e.lessons >= 2 { return false; }
        let class = e.school.filter(|&s| world.opened(s));
        if school {
            class == Some(n)
        } else {
            class.is_none() && crate::rules::mood::apart(h, b) <= crate::rules::mood::NEAR
                && world.near_child_place(*i, b.kind) == Some(n)
        }
    }) else { return };
    let [x, z] = if school { [0.52, 1.13] } else { [-0.29, 0.70] };
    let topic = u32::from(home) * 17;
    for i in 0..u32::from(h.education.children) {
        let p = [x + i as f32 * 0.34, z];
        let deed = talk(i == 0, topic, t);
        let pose = Pose { deed, time: t, age: Age::Child, ..Pose::STILL };
        put(world, out, b, p, if i == 0 { 0.0 } else { PI }, h.level, hash(topic + i), pose);
    }
}

/// In clear nights somebody comes out of the observatory and looks up.
fn stars(world: &World, n: u16, b: &Building, out: &mut Vec<Somebody>) {
    let (part, h, u) = slot(world, hash(u32::from(n) * 977 + 3));
    if !(0.53..0.88).contains(&part) {
        return;
    }
    let who = hash(h ^ 40);
    let way = Walk(&[(0.0, 0.0, [0.0, 0.62]), (2.0, 2.0, [0.0, 0.90]), (4.5, 40.0, [-0.55, 0.88]), (42.5, 42.5, [0.0, 0.90]), (44.5, 44.5, [0.0, 0.62])]);
    if u < 44.5 {
        let (p, turn, step) = way.pose(u, OUT - 0.5, actors::height(who, Age::Grown));
        let deed = if step == 0.0 { Deed::Look } else { Deed::Free };
        put(world, out, b, p, turn, 2, who, Pose { deed, step, time: seconds(world), lantern: true, ..Pose::STILL });
    }
}

/// Three people help the tractor: they hoe, sow and mow. While it ploughs here
/// they stand at the edge and talk. Who they are and when they come and go is
/// in `street/hands.rs`.
fn field(world: &World, hands: &[Hand], n: u16, b: &Building, out: &mut Vec<Somebody>) {
    let t = seconds(world);
    let m = middle(world, b);
    let company = on_field(hands, n).filter(|h| h.n < 2 && h.aside >= 1.0).count() == 2;
    for h in on_field(hands, n) {
        let (i, who, trade, edge) = (h.n, h.look, h.trade, h.edge);
        let tall = actors::height(who, Age::Grown);
        let aside = smooth(0.0, 1.0, h.aside);
        // Along a furrow and back, in the next one the other way round. Who
        // hoes or mows goes on by a step now and then.
        let lane = |t: f32| {
            let run = t / 7.0 + unit(hash(who)) * 20.0;
            (if trade == 1 { run * 0.75 } else { floor(run) + smooth(0.84, 1.0, fract(run)) }) * 0.22
        };
        let row = if edge[1] < 0.0 { 2 - i } else { i };
        let k = fract(lane(t) / 6.0) * 6.0;
        let here = [if k < 3.0 { k - 1.5 } else { 4.5 - k }, -1.235 + 0.93 * row as f32];
        let p = [mix(here[0], edge[0], aside), mix(here[1], edge[1], aside)];
        let goes = h.aside > 0.0 && h.aside < 1.0;
        let (turn, step) = if goes {
            let to = if h.back { -1.0 } else { 1.0 };
            let d = [(edge[0] - here[0]) * to, (edge[1] - here[1]) * to];
            (atan2(-d[1], d[0]), if h.back { 1.0 - aside } else { aside } * far(here, edge) * PACE / tall + 0.001)
        } else if h.aside >= 1.0 {
            // The first two talk, the others look at the tractor.
            (if i < 2 && company { [0.0, PI][i as usize] } else if edge[1] < 0.0 { OUT } else { IN }, 0.0)
        } else {
            let moves = lane(t + 0.05) - lane(t - 0.05) > 0.001;
            (if fract(lane(t) / 6.0) < 0.5 { 0.0 } else { PI }, if moves { lane(t) * PACE / tall + 0.001 } else { 0.0 })
        };
        let scythe = trade == 2;
        let deed = if goes {
            if trade == 1 { Deed::Free } else { Deed::Shoulder(scythe) }
        } else if h.aside <= 0.0 {
            [Deed::Hoe, Deed::Sow, Deed::Mow][trade as usize]
        } else if i < 2 && company {
            talk(i == 0, u32::from(n) * 631, t)
        } else if trade == 1 {
            Deed::Free
        } else {
            Deed::Rest(scythe)
        };
        let part = (world.now % weather::DAY) as f32 / weather::DAY as f32;
        let level = world.building(h.house).map_or(1, |b| b.level);
        // The field is 0.05 high, its edge a little lower.
        out.push(Somebody { at: [m[0] + p[0], m[1] + 0.055, m[2] + p[1]], turn, level, n: who, pose: Pose { deed, step, time: t, lantern: part > 0.47 && !deed.busy(), ..Pose::STILL } });
    }
}

impl Painter {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn life(&self, world: &World, by: &Looker, s: &mut Shape, below: &mut Sprites, lamps: &mut Vec<V3>, signs: bool) {
        for (n, b) in world.all() {
            if by.dot(middle(world, b), REACH).is_none() {
                continue;
            }
            for one in at(world, &self.street.hands, n, b) {
                let Some(dot) = by.dot(one.at, 0.6) else { continue };
                s.dot = dot;
                let tall = actors::height(one.n, one.pose.age);
                let place = mul(&moved(one.at), &turned(1, one.turn));
                if one.pose.lantern {
                    lamps.push(point(&place, flame(tall)));
                }
                if !signs && !self.simple {
                    below.shadow(one.at, 0.26 * tall);
                }
                s.within(place, |s| actors::act(s, one.level, one.n, &one.pose));
            }
        }
    }
}
