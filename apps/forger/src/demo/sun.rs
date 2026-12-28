//! The last chapter: a ring beside the line is lit, two towns get their
//! power from it, and the end is told in the first village.

use super::{light, ring_yard, Demo, Scene};
use crate::block::*;
use crate::math::*;
use crate::physics::Cell;
use crate::state::GameState;
use crate::story::choices::LIGHT;
use crate::story::tasks::FEAST;
use crate::tokamak::Wish;

/// Blocks between the middle of the yard and the line.
const AWAY: i32 = 24;

/// `way` is the answer to the last question.
pub fn last_chapter(s: &mut GameState, way: u8) -> Demo {
    let mut demo = super::fog::plant(s);
    demo.scene = Scene::each(move |s, second, new| work(s, way, second, new));
    if let Some(c) = &mut s.campaign {
        let mut told = c.story.pack();
        for n in (0..=70).filter(|n| !(16..=17).contains(n)) {
            told[n / 8] |= 1 << (n % 8);
        }
        told[16..24].fill(1);
        told[24] = 0;
        told.truncate(16 + 9 + 5);
        c.story = crate::story::Story::unpack(&told).unwrap_or_default();
        c.tale = None;
    }
    demo
}

/// The middle of the yard on the most level land behind a mast. Slow, asked
/// only once.
fn place(s: &GameState) -> Option<Cell> {
    let world = &s.sim.world;
    let bed = super::lastrail::bed(world, 1);
    let yard = |c: &Cell| [c[0] + 11, c[1] - 1, c[2] + 3 + AWAY];
    let rough = |c: &&Cell| {
        let [x, y, z] = yard(c);
        let hills: i32 = (-40..=40).step_by(8).flat_map(|i| (-24..=40).step_by(8).map(move |k| (i, k))).map(|(i, k)| {
            let h = world.height(x + i, z + k);
            (h - y).abs().min(12) + if h <= crate::world::SEA_LEVEL && i.abs().max(k.abs()) < 20 { 60 } else { 0 }
        }).sum();
        hills
    };
    let free = |c: &&Cell| world.village(c[0], c[2]).is_none_or(|v| (v.pos[0] - c[0]).abs().max((v.pos[2] - c[2]).abs()) > 90);
    bed.iter().step_by(light::SPAN).filter(free).min_by_key(rough).map(yard)
}

/// The last piece of cable, between the ring and the mast.
fn connect(s: &mut GameState, [x, y, z]: Cell) {
    for k in ring_yard::HALF - 3..AWAY {
        s.sim.world.set_block(x - 11, y, z - k, CONCRETE);
        s.sim.world.set_block(x - 11, y + 1, z - k, CABLE);
        s.sim.world.set_block(x - 11, y + 2, z - k, AIR);
    }
}

fn yard(s: &mut GameState, [x, y, z]: Cell) {
    s.sim.world.ensure_chunks_around(x, z, 4);
    let half = ring_yard::HALF + 2;
    for (i, k) in (-half..=half).flat_map(|i| (-half..=half).map(move |k| (i, k))) {
        (0..=16).for_each(|h| s.sim.world.set_block(x + i, y + h, z + k, AIR));
        s.sim.world.set_block(x + i, y - 1, z + k, CONCRETE);
    }
    ring_yard::build(&mut s.sim.world, [x, y, z]);
    for _ in 0..8 {
        s.sim.rings.load(&s.sim.world, [x, y + 2, z], DROPS);
    }
    // The scene need not wait minutes for the cold.
    if let Some(u) = s.sim.rings.units.get_mut(&[x, y + 2, z]) {
        u.ring.cold = 19.0;
    }
}

fn look(s: &mut GameState, from: V3, to: V3) {
    let way = sub(to, add(from, [0.0, 1.6, 0.0]));
    super::camera::stand(s, from, atan2(way[0], -way[2]), atan2(-way[1], length([way[0], 0.0, way[2]])));
}

fn mark(s: &mut GameState, tasks: &[u8]) {
    let Some(c) = &mut s.campaign else { return };
    let mut told = c.story.pack();
    tasks.iter().for_each(|n| told[*n as usize / 8] |= 1 << (n % 8));
    told.truncate(16 + 9 + 5);
    c.story = crate::story::Story::unpack(&told).unwrap_or_default();
}

/// Every picture; `new` once a second.
pub(super) fn work(s: &mut GameState, way: u8, second: u32, new: bool) {
    if !new {
        return;
    }
    if second == 3 {
        if let Some(at) = place(s) {
            yard(s, at);
            light::line(s);
        }
    }
    let Some([x, y, z]) = s.sim.rings.units.keys().next().map(|h| [h[0], h[1] - 2, h[2]]) else { return };
    let heart = [x, y + 2, z];
    let at = |p: V3| add([x as f32 + 0.5, y as f32, z as f32 + 0.5], p);
    let ask = |s: &mut GameState, field, gas, heating| s.sim.rings.ask(heart, Wish { field, gas, heating });
    let done = |s: &GameState, n: u8| s.campaign.as_ref().is_some_and(|c| c.story.is_done(n));
    match second {
        3 => {
            look(s, at([9.0, 6.5, 11.0]), at([0.0, 2.0, 0.0]));
        }
        7 => ask(s, 1.0, 0.0, 0.0),
        12 => look(s, at([4.6, 2.6, 4.6]), at([0.0, 2.2, 0.0])),
        34 => {
            ask(s, 1.0, 0.8, 0.75);
            look(s, at([5.4, 3.4, 3.4]), at([0.0, 2.2, -0.6]));
        }
        _ => {}
    }
    if let Some(u) = s.sim.rings.units.get(&heart).filter(|u| u.ring.lit() && u.wish.heating > 0.0) {
        let wish = Wish { heating: 0.0, ..u.wish };
        s.sim.rings.ask(heart, wish);
    }
    let answered = s.campaign.as_ref().is_some_and(|c| c.story.way(LIGHT).is_some());
    if done(s, 74) && !answered {
        if let Some(c) = &mut s.campaign {
            c.story.decide(LIGHT, way);
        }
        mark(s, &[75, 76 + way]);
        connect(s, [x, y, z]);
        // From above one of the towns, whose lanterns wait for it.
        if let Some([x, h, z]) = s.sim.world.lines.village(1) {
            look(s, [x as f32 + 30.0, h as f32 + 20.0, z as f32 + 36.0], [x as f32, h as f32, z as f32]);
        }
    }
    let cities = s.campaign.as_ref().map_or(0, |c| c.sun.cities);
    if self::ready(second, cities) && !done(s, 79) && done(s, 75) {
        mark(s, &[79]);
        if let Some([x, h, z]) = s.sim.world.lines.village(0) {
            look(s, [x as f32 - 15.0, h as f32 + 6.0, z as f32 + 24.0], [x as f32, h as f32 + 9.0, z as f32]);
        }
    }
    // The feast begins on the platform; the picture needs the view above.
    if done(s, 79) && !done(s, FEAST) && second % 4 == 0 {
        mark(s, &[FEAST]);
        crate::theatre::after(s, FEAST);
    }
    let Some(c) = &s.campaign else { return };
    let part = c.sun.finale.as_ref().map(|f| f.part());
    let open = c.story.open().next().map_or("", |t| t.name);
    anyos_std::println!("forger: sun {}s task {} parts {:?} power {} cities {} of {} end {:?}", second, open, c.sun.parts, c.sun.power as i32, cities, s.sim.world.cities.len(), part);
}

/// Both towns have power for a while, so the lanterns are seen.
fn ready(second: u32, cities: u16) -> bool {
    cities >= 2 && second % 12 == 0
}
