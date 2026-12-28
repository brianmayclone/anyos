//! Game on a clearing in the morning: a herd grazes, one is aimed at, the
//! arrow flies. The scene draws and lets go with the same calls as a player.

use super::{Demo, Scene};
use crate::block::*;
use crate::life::{Order, Species};
use crate::math::*;
use crate::state::GameState;

/// With `tracks` they start close by, and only their prints stay.
pub fn hunt(s: &mut GameState, tracks: bool) -> Demo {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32 - 14);
    let y = (-6..=6).flat_map(|i| (-9..=9).map(move |k| (i, k))).map(|(i, k)| s.sim.world.height(x + i, z + k)).max().unwrap_or(70);
    let mut set = |c: [i32; 3], id| s.sim.world.set_block(x + c[0], y + c[1], z + c[2], id);
    for i in -9..=9 {
        for k in -12..=11 {
            (1..=14).for_each(|h| set([i, h, k], AIR));
            (-2..0).for_each(|h| set([i, h, k], DIRT));
            set([i, 0, k], if i.abs() < 2 && k > 2 { DIRT } else { GRASS });
        }
    }
    let at = |i: f32, k: f32| [x as f32 + i, y as f32 + 1.0, z as f32 + k];
    s.sim.life.creatures.clear();
    for (species, i, k, ahead) in [
        (Species::Deer, -0.6, 1.0, [1.0, 0.0, 0.25]),
        (Species::Deer, 3.4, -1.8, [-0.8, 0.0, 0.6]),
        (Species::Deer, -4.0, -3.0, [0.9, 0.0, 0.2]),
        (Species::Boar, 2.6, 2.6, [-1.0, 0.0, 0.4]),
        (Species::Boar, 4.6, 0.6, [-0.6, 0.0, 0.9]),
    ] {
        let c = s.sim.life.add(species, at(i, k));
        c.ahead = normalize(ahead);
        c.order = Order::Stay;
    }
    if tracks {
        for (c, k) in s.sim.life.creatures.iter_mut().zip([4.5, 3.5, 5.5, 5.0, 4.0]) {
            c.pos = at((c.id % 3) as f32 - 0.6, k);
        }
    }
    let [px, py, pz] = at(0.4, 8.6);
    s.player.move_to(px, py, pz);
    (s.player.yaw, s.player.pitch) = (0.0, 0.1);
    for _ in 0..12 {
        s.inventory.add_block(ARROW);
    }
    s.inventory.add_block(BOW);
    s.inventory.bind(BOW);
    if tracks {
        s.player.pitch = 0.6;
        return Demo { by_hand: true, ..hunter() };
    }
    hunter()
}

/// Wait, aim at the nearest deer, draw, let go, and again.
pub fn stalk(s: &mut GameState, now: u32) {
    let me = crate::session::own(s);
    let (x, y, z) = s.player.eye_position();
    let round = now % 7000;
    if round < 3000 {
        return;
    }
    let deer = s.sim.life.creatures.iter().filter(|c| c.species == Species::Deer && !c.is_down()).map(|c| add(c.pos, [0.0, 0.98, 0.0])).min_by(|a, b| length(sub(*a, [x, y, z])).total_cmp(&length(sub(*b, [x, y, z]))));
    let Some(to) = deer.filter(|p| length(sub(*p, [x, y, z])) < 16.0) else {
        // Nobody left: read the tracks.
        crate::session::loose(s);
        s.player.pitch = 0.62;
        return;
    };
    if round < 5600 {
        let way = sub(to, [x, y, z]);
        let far = length(way);
        s.player.yaw = atan2(way[0], -way[2]);
        // A bit higher, the arrow falls on its way.
        s.player.pitch = atan2(-way[1], sqrt(way[0] * way[0] + way[2] * way[2])) - far * 0.0045;
        if s.sim.archery.pull(me) <= 0.0 {
            crate::session::draw(s);
        }
    } else {
        crate::session::loose(s);
    }
}


fn hunter() -> Demo {
    Demo::of(Scene::always(|demo, s, beat| {
        if !demo.by_hand {
            stalk(s, beat.ms);
        }
    }))
}
