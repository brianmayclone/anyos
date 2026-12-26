//! Wheat below glass while snow lies outside, then a round with the mail.

use super::errands::look;
use super::{wolves, Demo, Scene};
use crate::block::*;
use crate::math::*;
use crate::net::server::HOST;
use crate::state::GameState;

/// Half of its size, and the height of the walls.
const WIDE: i32 = 7;
const LONG: i32 = 5;
const HIGH: i32 = 4;
/// Blocks from the home station.
const AWAY: i32 = 22;
const MAIL: u32 = 26;

pub fn glasshouse(s: &mut GameState) -> Demo {
    let mut demo = wolves::wolves(s, 0);
    demo.scene = Scene::Glasshouse;
    if let Some(c) = &mut s.campaign {
        c.pinned = Some(125);
    }
    demo
}

pub(super) fn work(s: &mut GameState, second: u32, new: bool) {
    let Some([hx, _, hz]) = s.sim.world.lines.home().filter(|_| new) else { return };
    let [x, z] = [hx, hz + AWAY];
    let engine = s.sim.rails.seen.iter().filter(|e| e.kind == LOCO && (e.pos[0] - hx as f32).abs() < 1500.0).last().map(|e| (e.id, e.pos.map(floor), e.speed));
    let round = s.campaign.as_ref().and_then(|c| c.post.round);
    let ears = s.campaign.as_ref().map_or(0, |c| c.errands.glass);
    anyos_std::println!("forger: glasshouse {}s ears {} warmth {:.2} engine {:?} round {:?}", second, ears, s.sim.weather.cold(), engine, round);
    let y = s.sim.world.height(x, z);
    let to = |a: f32, b: f32, up: f32| [x as f32 + 0.5 + a, y as f32 + 1.0 + up, z as f32 + 0.5 + b];
    match second {
        2 => look(s, to(0.0, 12.0, 2.0), to(0.0, 0.0, 1.0)),
        5 => build(s, [x, y, z]),
        6 => look(s, to(-11.0, 10.0, 2.0), to(0.0, 0.0, 1.0)),
        14 => look(s, to(-5.5, 0.0, 0.1), to(4.0, 0.0, 0.8)),
        20 => look(s, to(0.0, 0.0, 0.1), to(5.0, -4.0, 2.2)),
        MAIL => {
            if let Some(c) = &mut s.campaign {
                c.pinned = Some(124);
            }
            // The one of the story went north, so another one waits here.
            let way = super::lastrail::bed(&s.sim.world, 1);
            let Some(&at) = way.get(2) else { return };
            for c in way.iter().filter(|c| crate::physics::rail::shape(&s.sim.world, **c).is_none()).copied().collect::<alloc::vec::Vec<_>>() {
                let shape = s.sim.world.lines.planned(c).unwrap_or(0);
                s.sim.world.set_block(c[0], c[1], c[2], rail_cell(shape));
            }
            let to = add(crate::sim::middle(at), [0.0, 1.0, 2.0]);
            s.player.move_to(to[0], to[1], to[2]);
            if s.sim.put(at, LOCO, add(crate::sim::middle(at), [1.0, 0.0, 0.0])) {
                s.sim.rails.step(&mut s.sim.world, |_| true, 0.0);
            }
        }
        28 => {
            let Some((id, ..)) = engine else { return };
            s.sim.rails.handle(HOST, id, COAL_ORE, 32);
            s.sim.rails.handle(HOST, id, AIR, 0);
        }
        38 => s.player.forward = true,
        // Brake for the platform of the next stop, and stand there.
        39.. => if let (Some((_, at, speed)), Some(r)) = (engine, round) {
            let left = s.sim.world.lines.village(r.next()).map_or(i32::MAX, |v| (v[0] - at[0]).abs());
            s.player.forward = left as f32 > speed * speed * 1.1 + 6.0 && left > 6;
            s.player.backward = !s.player.forward && speed > 0.3;
        },
        _ => {}
    }
}

fn build(s: &mut GameState, [x, y, z]: [i32; 3]) {
    let w = &mut s.sim.world;
    for (a, b) in (-WIDE - 2..=WIDE + 2).flat_map(|a| (-LONG - 2..=LONG + 2).map(move |b| (a, b))) {
        let (inside, wall) = (a.abs() < WIDE && b.abs() < LONG, a.abs() == WIDE && b.abs() <= LONG || b.abs() == LONG && a.abs() <= WIDE);
        (-4..0).for_each(|h| w.set_block(x + a, y + h, z + b, STONE));
        (1..=HIGH + 6).for_each(|h| w.set_block(x + a, y + h, z + b, AIR));
        let ditch = inside && b.abs() == 2;
        w.set_block(x + a, y, z + b, match (inside, wall) {
            (true, _) if ditch => WATER,
            (true, _) if b == 0 => WOOD_PLANKS,
            (true, _) => WET_FIELD,
            (_, true) => BRICK,
            _ => GRASS,
        });
        if inside && !ditch && b != 0 {
            // Mostly ripe, some of it was sown later.
            w.set_block(x + a, y + 1, z + b, wheat_cell(if (a * 7 + b * 3).rem_euclid(9) == 0 { 2 } else { RIPE }));
        }
        if wall {
            let post = a.abs() == WIDE && b.abs() == LONG || a % 4 == 0 && b.abs() == LONG;
            (1..HIGH).for_each(|h| w.set_block(x + a, y + h, z + b, if post { WOOD_LOG } else if h == 1 { BRICK } else { GLASS }));
        }
        if inside || wall {
            w.set_block(x + a, y + HIGH, z + b, if wall { WOOD_PLANKS } else { GLASS });
        }
    }
}
