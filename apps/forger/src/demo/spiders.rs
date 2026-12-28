//! Spiders beside each other: every size and mood, a skin and a tame one. Or
//! a night with them, to walk about in.

use super::{Demo, Scene};
use crate::angling::State;
use crate::block::*;
use crate::life::spider::Nature;
use crate::life::{Order, Species};
use crate::math::*;
use crate::net::server::HOST;
use crate::state::GameState;

/// What stands there, from left to right.
const ROW: usize = 6;

pub fn spiders(s: &mut GameState, night: bool) -> Demo {
    let demo = super::hunt::hunt(s, true);
    s.sim.life.creatures.clear();
    for id in [ROD, MEAT, SHED, SHED_LARGE, SHED_HUGE, CHITIN, GEL, BANDAGE, ARMOUR, TORCH] {
        s.inventory.gain(id, 8);
    }
    let (x, y, z) = s.player.position();
    let [x, y, z] = cell([x, y + 0.1, z]);
    for i in 0..ROW {
        s.sim.life.add(Species::Spider, [x as f32, y as f32, z as f32 - 3.0 - i as f32]);
    }
    if !night {
        s.inventory.bind(AIR);
        s.player.pitch = 0.3;
        s.sim.world.set_block(x + 2, y, z - 4, SHED_LARGE);
        s.sim.world.set_block(x - 2, y, z - 5, SHED);
        return Demo::of(Scene::always(move |_, s, beat| act(s, [x, y, z], beat.ms)));
    }
    // One is tame, one is angry, the others go their ways.
    for (i, c) in s.sim.life.creatures.iter_mut().enumerate() {
        c.nature = Nature { until: 20.0 + i as f32 * 60.0, angry: i == 1, tame: i == 0, stage: (i == 5) as u8 * 2, ..Nature::default() };
        if i == 0 {
            (c.master, c.farm.kept) = (HOST, true);
        } else {
            c.pos = [x as f32 + (i as f32 - 3.0) * 2.0, y as f32, z as f32 - 11.0 - (i % 3) as f32 * 2.0];
        }
        c.health = c.whole();
    }
    s.inventory.bind(ROD);
    s.player.pitch = 0.15;
    demo
}

/// They hold still, and every three seconds something else is to be seen.
fn act(s: &mut GameState, [x, y, z]: [i32; 3], now: u32) {
    let part = now / 3000 % 4;
    s.sim.life.creatures.retain(|c| c.species == Species::Spider);
    for (i, c) in s.sim.life.creatures.iter_mut().enumerate() {
        let n = &mut c.nature;
        let turned = n.turned;
        *n = Nature { turned, until: 999.0, ..Nature::default() };
        match i {
            0 => (n.tame, n.joy) = (true, 5.0),
            1 => n.rears = true,
            2 => (n.angry, n.stage) = (true, 1),
            3 => (n.angry, n.stage) = (true, 3),
            4 => (n.molt, n.soft) = if part < 2 { (9.0, 0.0) } else { (0.0, 5.0) },
            _ => (n.tame, n.plates, n.stage) = (true, 2, 1),
        }
        c.pos = [x as f32 + 0.5 + [-1.4, -0.4, 0.8, 0.9, -1.5, -3.2][i.min(5)], y as f32, z as f32 - [2.4, 2.5, 2.9, 5.6, 4.6, 4.4][i.min(5)]];
        c.ahead = [[0.0, 0.0, 1.0], [0.7, 0.0, 0.7], [-1.0, 0.0, 0.1], [0.3, 0.0, 1.0]][part as usize];
        (c.vel, c.hurt, c.master, c.order) = ([0.0; 3], 9.0, HOST, Order::Stay);
        c.health = c.whole();
        c.stride = if part == 0 { 0.0 } else { now as f32 * 0.0015 };
    }
}

/// One spider before an angler: a small one, or a large and angry one.
pub fn rod(s: &mut GameState, large: bool) -> Demo {
    spiders(s, true);
    s.sim.life.creatures.truncate(1);
    let [x, y, z] = place(s);
    for c in &mut s.sim.life.creatures {
        c.pos = [x, y, z - 8.0];
        c.nature = Nature { until: 60.0, angry: large, stage: large as u8 * 2, ..Nature::default() };
        (c.master, c.farm.kept, c.health) = (0, false, c.whole());
    }
    // Seen from outside this shows the armour as well.
    s.vitals.wear(crate::survival::Outfit::Chitin);
    s.outside = large;
    Demo::of(Scene::always(|_, s, _| lure(s)))
}

fn place(s: &GameState) -> V3 {
    let (x, y, z) = s.player.position();
    [x, y, z]
}

/// Throws at the spider and pulls it in without tearing the line.
fn lure(s: &mut GameState) {
    let Some((at, wild)) = s.sim.life.creatures.iter().find(|c| c.species == Species::Spider).map(|c| (c.pos, c.is_wild_spider())) else { return };
    let (x, y, z) = s.player.eye_position();
    let way = sub(at, [x, y, z]);
    s.player.yaw = atan2(way[0], -way[2]);
    s.player.pitch = 0.3;
    let line = s.sim.angling.line(HOST).map(|l| (l.state, l.strain, l.runs));
    match line {
        Some((State::Beast, strain, runs)) => {
            crate::session::reel(s, strain < 0.6 && !runs);
        }
        None if wild => {
            crate::session::cast(s);
        }
        _ => {}
    }
}
