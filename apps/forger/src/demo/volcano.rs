//! A volcano wakes up, spits and is seen from its slope and from above.
//! Afterwards a look at a lake of lava under it.

use super::camera::look;
use super::{Demo, Scene};
use crate::block;
use crate::math::*;
use crate::sim::volcano::{around, RUMBLES};
use crate::state::GameState;

/// Blocks in which a volcano is looked for.
const FAR: f32 = 4000.0;
/// Seconds after the first lump at which the view changes.
const VIEWS: [f32; 5] = [12.0, 50.0, 85.0, 105.0, 125.0];

pub fn volcano(s: &mut GameState) -> Demo {
    let (x, y, z) = s.sim.world.spawn();
    let found = around(&s.sim.world, [x, y, z], FAR).first().copied();
    match found {
        Some(v) => anyos_std::println!("forger: volcano at {:?}", v.pos),
        None => anyos_std::println!("forger: volcano none, land {}", s.sim.world.land),
    }
    s.player.set_flying(true);
    let Some(v) = found else { return Demo::of(Scene::Look) };
    let rim = v.pos.map(|c| c as f32);
    let from = move |far: f32, up: f32| [rim[0] - v.way[0] * far, v.brim() as f32 + up, rim[2] - v.way[1] * far];
    let top = [rim[0], v.brim() as f32, rim[2]];
    let mut shown = 0;
    // The views follow the volcano, and a slow machine gets more steps.
    Demo::of(Scene::each(move |s, second, new| {
        for _ in 0..40 {
            if !s.sim.volcanoes.awake.iter().any(|a| a.of.pos == v.pos && a.age + 5.0 < second as f32) {
                break;
            }
            crate::session::step(s);
        }
        let age = s.sim.volcanoes.awake.iter().find(|a| a.of.pos == v.pos).map(|a| a.age);
        let due = match age {
            None => 0,
            Some(a) => 1 + VIEWS.iter().filter(|from| a > RUMBLES + **from).count(),
        };
        if new && second == 0 {
            look(s, from(150.0, 20.0), top);
        }
        if new && second == 4 {
            let woken = s.sim.volcanoes.call(&s.sim.world, top).is_some();
            anyos_std::println!("forger: volcano wakes {}", woken);
        }
        if due > shown {
            shown = due;
            match due {
                1 | 2 => look(s, from(44.0, 24.0), top),
                // The side on which it runs down.
                3 => look(s, [rim[0] + v.way[0] * 46.0, top[1] + 8.0, rim[2] + v.way[1] * 46.0], add(top, [v.way[0] * 16.0, -6.0, v.way[1] * 16.0])),
                4 => look(s, from(120.0, 24.0), top),
                5 => below(s, top, 2.4),
                _ => below(s, top, -1.2),
            }
        }
        if new && second % 5 == 0 {
            anyos_std::println!("forger: volcano {}s {:?} view {} flowing {} shake {:.2}", second, age, shown, s.sim.volcanoes.flowing(), s.shake);
        }
    }))
}

/// So far above a lake of lava under the volcano, or in it.
fn below(s: &mut GameState, top: V3, up: f32) {
    let (x, z) = (floor(top[0]), floor(top[2]));
    let world = &s.sim.world;
    let mut cells = (-40..=40).flat_map(|dx| (-40..=40).map(move |dz| (x + dx, z + dz))).flat_map(|(x, z)| (3..30).map(move |y| [x, y, z]));
    let lake = cells.find(|&[x, y, z]| [0, 3, 6].iter().all(|dx| world.get_block(x + dx, y, z) == block::LAVA && (1..4).all(|h| world.get_block(x + dx, y + h, z) == block::AIR)));
    anyos_std::println!("forger: volcano lake {:?}", lake);
    if let Some(c) = lake {
        let c = c.map(|v| v as f32 + 0.5);
        look(s, add(c, [0.0, up, 0.0]), add(c, [8.0, 0.0, 1.0]));
    }
}

/// Three equal spills on stepped rock. The last channel meets water.
pub fn spill(s: &mut GameState) -> Demo {
    use crate::block::{AIR, BASALT, LAVA, STONE, WATER};
    let (px, _, pz) = s.player.position();
    let (x, z) = (px as i32, pz as i32 - 6);
    let world = &mut s.sim.world;
    let y = world.top(x, z).clamp(crate::world::SEA_LEVEL + 6, 105);
    for dx in -7i32..=7 {
        for dz in -6i32..=6 {
            let surface = y + (4 - dx).clamp(0, 8) / 2;
            let channel = (-4..=4).contains(&dx) && matches!(dz, -3 | 0 | 3);
            let floor = surface - channel as i32;
            for h in y - 2..=world.top(x + dx, z + dz).max(y + 6) {
                let id = if h <= floor { STONE } else { AIR };
                world.set_block(x + dx, h, z + dz, id);
            }
        }
    }
    world.set_block(x + 4, y, z + 3, WATER);
    look(s, [x as f32 + 7.0, y as f32 + 10.0, z as f32 + 8.0],
        [x as f32 + 0.5, y as f32 + 2.0, z as f32 + 0.5]);
    Demo::of(Scene::steps(move |s, second| {
        if second == 2 {
            for dz in [-3, 0, 3] {
                s.sim.world.set_block(x - 4, y + 5, z + dz, LAVA);
            }
        }
        if second <= 12 || second % 5 == 0 {
            let (mut liquid, mut rock, mut far) = (0, 0, -4);
            for (&(cx, cy, cz), &id) in &s.sim.world.modifications {
                if (x - 7..=x + 7).contains(&cx) && (z - 6..=z + 6).contains(&cz) && cy >= y - 2 && matches!(id, LAVA | BASALT) {
                    liquid += (id == LAVA) as i32;
                    rock += (id == BASALT) as i32;
                    far = far.max(cx - x);
                }
            }
            anyos_std::println!("forger: spill {}s liquid={} basalt={} advance={}", second, liquid, rock, far + 4);
        }
    }))
}
