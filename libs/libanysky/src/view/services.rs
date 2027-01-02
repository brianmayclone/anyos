//! What the town office pays for a season, where people see it: a warming
//! parlour and a doctor's wagon at a depot, a playground on wheels in a lane
//! and somebody who guards a depot all night.

use alloc::vec::Vec;

use super::models::Looker;
use super::motion::{Age, Deed, Pose};
use super::scene::{middle, quarter_matrix, upon};
use super::shape::*;
use super::skin::*;
use super::sprites::{Face, Sprites};
use super::{actors, tractor};
use crate::math::*;
use crate::rules::island::{place, Top};
use crate::rules::projects::Project;
use crate::rules::World;

const RED: Paint = [0.62, 0.20, 0.13, 0.05];
const GREEN: Paint = [0.16, 0.36, 0.27, 0.35];
const CREAM: Paint = [0.80, 0.74, 0.60, 0.05];
/// Places in the yard of a depot, out of the way of its gates.
const PARLOUR: V3 = [-0.74, 0.1, 1.15];
const WAGON: V3 = [0.08, 0.1, 1.18];
const GUARD: V3 = [0.0, 0.1, 0.98];

#[allow(clippy::too_many_arguments)]
pub(super) fn draw(world: &World, by: &Looker, s: &mut Shape, [smoke, below]: [&mut Sprites; 2], lamps: &mut Vec<V3>, face: Face, night: f32, plain: bool, light: V3) {
    let t = (world.now % 600_000) as f32 / 1000.0;
    for project in world.projects.active.iter().flatten() {
        let (m, yard) = match *project {
            Project::Play(i) => {
                let [x, y] = place(usize::from(i));
                let (x, z) = (x as f32 + 0.5, y as f32 + 0.5);
                // Along the road, close to its edge.
                let along = [0, 2].into_iter().any(|k| { let [a, b] = World::neighbour(x as i32, z as i32, k); world.field(a, b).top.road() });
                // A lamp of the road would stand at the first side that is free.
                let free = (0..4).find(|k| { let [a, b] = World::neighbour(x as i32, z as i32, *k); let f = world.field(a, b); f.top == Top::Free && f.building == 0 });
                let out = if free.is_some_and(|k| k < 2 && (k == 1) == along) { -0.28 } else { 0.28 };
                let (at, turn) = if along { ([x, world.height_at(x, z + out), z + out], 0.0) } else { ([x + out, world.height_at(x + out, z), z], PI / 2.0) };
                (upon(world, at, turn, 0.3), false)
            }
            Project::Warmth(d) | Project::Surgery(d) | Project::Watch(d) => {
                let Some(b) = world.building(d) else { continue };
                (mul(&moved(middle(world, b)), &quarter_matrix(b.turn)), true)
            }
            Project::Shift(_) => continue,
        };
        let place = match project { Project::Warmth(_) => PARLOUR, Project::Surgery(_) => WAGON, Project::Watch(_) => GUARD, _ => [0.0; 3] };
        let m = mul(&m, &moved(place));
        let at = point(&m, [0.0; 3]);
        let Some(dot) = by.dot(at, 1.0) else { continue };
        s.dot = dot;
        match project {
            Project::Warmth(_) => {
                s.within(m, |s| parlour(s, t));
                if !plain { smoke.puffs(face, point(&m, [-0.17, 0.72, -0.10]), t * 1.2, true, 0.28, light); }
            }
            Project::Play(_) => { s.within(m, |s| fair(s, t, night)); }
            Project::Surgery(_) => { s.within(m, |s| wagon(s, t)); }
            // Goes up and down between the gates, and only at night.
            Project::Watch(_) if night > 0.35 => {
                let k = fract(t / 24.0);
                let (x, back) = if k < 0.5 { (mix(-0.95, 0.95, smooth(0.0, 0.42, k)), 0.0) } else { (mix(0.95, -0.95, smooth(0.5, 0.92, k)), PI) };
                let walks = (k < 0.42) || (0.5..0.92).contains(&k);
                let pose = Pose { step: if walks { x * if back > 0.0 { -1.0 } else { 1.0 } * super::motion::PACE + 20.0 } else { 0.0 }, time: t, lantern: true, ..Pose::STILL };
                let m = mul(&m, &mul(&moved([x, 0.0, 0.0]), &turned(1, back)));
                s.within(m, |s| actors::watch(s, 71, &pose));
                lamps.push(point(&m, [0.06, 0.20, -0.10]));
            }
            _ => continue,
        }
        if !plain && yard && !matches!(project, Project::Watch(_)) {
            below.below([at[0], at[1] + 0.005, at[2]], 0.0, [0.9, 0.7], 0.5);
        }
    }
}

/// A cloth on four poles, below it a stove, a kettle with tea and benches.
fn parlour(s: &mut Shape, t: f32) {
    s.paint(WOOD).of(PLANKS).block([0.0; 3], [0.84, 0.03, 0.56]);
    for (x, z) in [(-0.38, -0.25), (0.38, -0.25), (-0.38, 0.25), (0.38, 0.25)] {
        s.paint(DARK_WOOD).of(PLANKS).block([x, 0.0, z], [0.03, 0.50, 0.03]);
    }
    for k in 0..7 {
        s.paint(if k % 2 == 0 { RED } else { CREAM }).of(CLOTH).gable([-0.39 + 0.13 * k as f32, 0.49, 0.0], [0.131, 0.19, 0.64]);
    }
    s.paint(BRASS).of(BRUSHED).tube([-0.47, 0.685, 0.0], [0.47, 0.685, 0.0], 0.012, 0.012, 6);
    // The stove with its pipe through the roof.
    let glow = 0.8 + 0.2 * sin(t * 7.0) * sin(t * 4.3);
    s.paint(IRON).of(PLATE).post([-0.17, 0.05, -0.10], 0.19, 0.075, 12).dome([-0.17, 0.24, -0.10], [0.075, 0.04, 0.075], 12);
    s.paint([FIRE[0], FIRE[1] * glow, FIRE[2], 1.95]).of(PLAIN).block([-0.17, 0.09, -0.024], [0.07, 0.055, 0.012]);
    s.paint(IRON).of(PLAIN).post([-0.17, 0.26, -0.10], 0.46, 0.019, 7).paint(BRASS).of(BRUSHED).ring([-0.17, 0.20, -0.10], 0.077, 0.007, 12).ring([-0.17, 0.62, -0.10], 0.024, 0.008, 8);
    // Tea out of a tall kettle.
    s.paint(WOOD).of(PLANKS).block([0.15, 0.03, -0.14], [0.30, 0.16, 0.14]);
    s.paint(COPPER).of(BRUSHED).lathe([0.10, 0.19, -0.14], &[[0.0, 0.030], [0.02, 0.045], [0.08, 0.050], [0.11, 0.030], [0.12, 0.0]], 10, true);
    s.paint(BRASS).ball([0.10, 0.318, -0.14], [0.011; 3], 5).tube([0.10, 0.215, -0.10], [0.10, 0.205, -0.065], 0.007, 0.007, 5);
    for x in [0.20, 0.245, 0.285] { s.paint(CREAM).of(PLAIN).post([x, 0.19, -0.11], 0.030, 0.012, 6); }
    if s.far() { return; }
    s.paint(LAMP).of(PLAIN).ball([0.20, 0.44, 0.10], [0.030, 0.036, 0.030], 7);
    for (i, (x, z, turn, deed)) in [(-0.17, 0.12, PI / 2.0, Deed::Tinker), (0.05, 0.10, 2.2, Deed::Drink), (0.24, 0.09, 2.5, Deed::Drink), (0.14, -0.235, -PI / 2.0, Deed::Talk)].into_iter().enumerate() {
        let pose = Pose { deed, time: t + i as f32 * 1.7, age: if i == 2 { Age::Old } else { Age::Grown }, ..Pose::STILL };
        s.within(mul(&moved([x, 0.03, z]), &turned(1, turn)), |s| actors::act(s, 1, 40 + i as u32 * 13, &pose));
    }
}

fn wheels(s: &mut Shape, at: &[f32], half: f32, r: f32) {
    for x in at {
        s.paint(IRON).of(PLAIN).tube([*x, r, -half], [*x, r, half], 0.012, 0.012, 5);
        for z in [-half, half] { s.within(moved([*x, r, z]), |s| { s.paint(BRASS).wheel(r, 0.024, 8); }); }
    }
}

/// A small roundabout on a cart, with flags and somebody who turns it.
fn fair(s: &mut Shape, t: f32, night: f32) {
    wheels(s, &[-0.20, 0.20], 0.17, 0.065);
    s.paint(GREEN).of(PLANKS).block([0.0, 0.085, 0.0], [0.62, 0.045, 0.32]);
    s.paint(BRASS).of(BRUSHED).block([0.0, 0.10, 0.163], [0.62, 0.012, 0.008]).block([0.0, 0.10, -0.163], [0.62, 0.012, 0.008]);
    let plays = night < 0.35;
    let angle = if plays { t * 0.9 } else { 0.4 };
    s.paint(BRASS).post([0.0, 0.13, 0.0], 0.43, 0.014, 7);
    s.within(mul(&moved([0.0, 0.13, 0.0]), &turned(1, angle)), |s| {
        s.paint(WOOD).of(PLANKS).post([0.0; 3], 0.025, 0.235, 16);
        for i in 0..8 {
            s.within(turned(1, i as f32 * TAU / 8.0), |s| {
                // The roof is striped, piece by piece.
                let (r, a) = (0.285, PI / 8.0);
                let p = [[0.0, 0.47, 0.0], [r * cos(a), 0.35, r * sin(a)], [r * cos(a), 0.35, -r * sin(a)]];
                let n = normalize([0.42, 1.0, 0.0]);
                s.paint(if i % 2 == 0 { RED } else { CREAM }).of(CLOTH);
                s.tri(p, [n; 3]);
                s.tri([p[0], p[2], p[1]], [[-n[0], -n[1], 0.0]; 3]);
                if i % 2 == 0 {
                    let y = 0.085 + if plays { 0.03 * sin(t * 2.6 + i as f32) } else { 0.0 };
                    s.paint(BRASS).of(BRUSHED).post([0.17, 0.02, 0.0], 0.35, 0.007, 5);
                    s.paint([RED, GREEN, CREAM, [0.80, 0.50, 0.13, 0.1]][i / 2]).of(PLAIN).ball([0.17, y + 0.02, 0.0], [0.028, 0.030, 0.062], 7).tube([0.17, y + 0.03, 0.045], [0.17, y + 0.085, 0.066], 0.019, 0.015, 6).ball([0.17, y + 0.092, 0.078], [0.014, 0.016, 0.028], 6);
                    if plays && !s.far() && i != 4 {
                        let pose = Pose { deed: Deed::Sit(1.0), age: Age::Child, time: t, ..Pose::STILL };
                        s.within(mul(&moved([0.17, y - 0.045, -0.005]), &turned(1, -PI / 2.0)), |s| actors::act(s, 1, 50 + i as u32 * 7, &pose));
                    }
                }
            });
        }
        s.paint(BRASS).of(BRUSHED).ring([0.0, 0.35, 0.0], 0.27, 0.010, 20).ball([0.0, 0.485, 0.0], [0.020; 3], 7);
    });
    if s.far() { return; }
    if plays {
        // The one who turns it, and two who wait.
        let pose = Pose { deed: Deed::Tinker, time: t, ..Pose::STILL };
        s.within(mul(&moved([-0.42, 0.0, 0.0]), &turned(1, 0.0)), |s| actors::act(s, 1, 23, &pose));
        for (i, (x, z)) in [(0.40, -0.10), (0.44, 0.06)].into_iter().enumerate() {
            let pose = Pose { deed: if i == 0 { Deed::Look } else { Deed::Talk }, age: Age::Child, time: t + i as f32 * 2.0, ..Pose::STILL };
            s.within(mul(&moved([x, 0.0, z]), &turned(1, PI - 0.5 + i as f32)), |s| actors::act(s, 1, 61 + i as u32 * 9, &pose));
        }
    }
    s.paint(COPPER).of(BRUSHED).tube([-0.31, 0.15, 0.0], [-0.37, 0.19, 0.0], 0.010, 0.010, 5);
}

/// The sign of everybody who heals: a drop of green glass in a ring of brass.
/// It looks to +z.
pub(super) fn healing(s: &mut Shape, at: V3, r: f32) {
    s.within(mul(&moved(at), &turned(0, PI / 2.0)), |s| {
        s.paint(CREAM).of(PLAIN).post([0.0; 3], 0.012, r, 18).paint(BRASS).of(BRUSHED).ring([0.0, 0.010, 0.0], r, r * 0.10, 18);
        s.paint(GREEN_LIGHT).of(PLAIN).block([0.0, 0.012, 0.0], [r * 0.34, 0.008, r * 1.15]).block([0.0, 0.0125, 0.0], [r * 1.15, 0.008, r * 0.34]);
    });
}

/// The doctor's wagon: a door with steps, a table in front and a lamp.
fn wagon(s: &mut Shape, t: f32) {
    wheels(s, &[-0.22, 0.22], 0.135, 0.075);
    s.paint(DARK_WOOD).of(PLANKS).block([0.0, 0.10, -0.02], [0.70, 0.035, 0.25]);
    s.paint(CREAM).of(PLANKS).block([0.0, 0.135, -0.02], [0.66, 0.29, 0.24]);
    s.paint(BRASS).of(BRUSHED).block([0.0, 0.20, -0.02], [0.67, 0.012, 0.25]).block([0.0, 0.415, -0.02], [0.67, 0.014, 0.25]);
    s.paint(COPPER_ROOF).of(SEAM).gable([0.0, 0.425, -0.02], [0.76, 0.10, 0.33]);
    s.paint(GREEN).of(PLANKS).block([0.18, 0.14, 0.102], [0.12, 0.245, 0.012]).paint(BRASS).ball([0.215, 0.25, 0.112], [0.009; 3], 5);
    s.paint(WOOD).of(PLANKS).block([0.18, 0.0, 0.18], [0.13, 0.045, 0.06]).block([0.18, 0.045, 0.14], [0.13, 0.05, 0.05]);
    s.paint(WINDOW).of(PLAIN).block([-0.20, 0.24, 0.101], [0.13, 0.11, 0.008]).paint(BRASS).of(BRUSHED).block([-0.20, 0.235, 0.104], [0.15, 0.010, 0.012]).block([-0.20, 0.35, 0.104], [0.15, 0.010, 0.012]).block([-0.20, 0.24, 0.106], [0.008, 0.11, 0.008]);
    healing(s, [-0.01, 0.30, 0.104], 0.065);
    tractor::lamp(s, [0.345, 0.32, -0.02], 0.026, LAMP);
    s.paint(IRON).tube([-0.35, 0.12, -0.02], [-0.37, 0.40, -0.02], 0.010, 0.010, 5);
    if s.far() { return; }
    for (i, (at, turn, deed)) in [([0.05, 0.0, 0.21], PI, Deed::Tinker), ([-0.10, 0.0, 0.21], 0.0, Deed::Talk), ([-0.28, 0.0, 0.20], -0.2, Deed::Listen)].into_iter().enumerate() {
        let pose = Pose { deed, time: t + i as f32, age: if i == 2 { Age::Old } else { Age::Grown }, ..Pose::STILL };
        s.within(mul(&moved(at), &turned(1, turn)), |s| if i == 0 { actors::healer(s, 84, &pose) } else { actors::act(s, 1, 84 + i as u32 * 5, &pose) });
    }
}
