//! Places set up before the player: a pond, a workshop, the animals.

use super::{Demo, Scene, Stop};
use crate::state::GameState;

/// One of every kind of creature side by side in front of the player.
pub fn zoo(s: &mut GameState) {
    use crate::life::{Order, Species};
    let (x, _, z) = s.player.position();
    let kinds = [Species::Woolly, Species::Hopper, Species::Hen, Species::Shaggy, Species::Husk, Species::Helper];
    for (i, species) in kinds.into_iter().enumerate() {
        let (cx, cz) = (x as i32 + 2 + i as i32 * 2, z as i32 - 3 - i as i32 % 2);
        let Some(y) = crate::life::ground(&s.sim.world, cx, cz) else { continue };
        let c = s.sim.life.add(species, [cx as f32 + 0.5, y as f32, cz as f32 + 0.5]);
        c.ahead = [0.0, 0.0, 1.0];
        c.order = Order::Stay;
        c.master = crate::net::server::HOST;
    }
}

/// A pond with torches at its shore beside a hut of two rooms, only one of
/// which has a torch.
pub fn pond(s: &mut GameState) -> Demo {
    use crate::block::*;
    let (px, _, pz) = s.player.position();
    let (x0, z0) = (px as i32 - 9, pz as i32 - 16);
    let y = (0..18).flat_map(|i| [s.sim.world.top(x0 + i, z0), s.sim.world.top(x0 + i, z0 + 13)]).max().unwrap_or(70);
    let w = &mut s.sim.world;
    for x in 0..19 {
        for z in 0..14 {
            for deep in (1..y).rev().take_while(|&d| d > y - 24) {
                if !w.is_solid(x0 + x, deep, z0 + z) {
                    w.set_block(x0 + x, deep, z0 + z, STONE);
                }
            }
            let (dx, dz) = (x as f32 - 4.6, z as f32 - 6.2);
            let round = dx * dx / 20.0 + dz * dz / 30.0;
            let floor = if x > 10 { WOOD_PLANKS } else if round < 1.5 { SAND } else { GRASS };
            w.set_block(x0 + x, y - 1, z0 + z, if floor == GRASS { DIRT } else { floor });
            w.set_block(x0 + x, y, z0 + z, if round < 1.0 { WATER } else { floor });
            for above in 1..20 {
                if w.get_block(x0 + x, y + above, z0 + z) != AIR {
                    w.set_block(x0 + x, y + above, z0 + z, AIR);
                }
            }
        }
    }
    let mut put = |x: i32, up: i32, z: i32, id| w.set_block(x0 + x, y + up, z0 + z, id);
    for (x, z) in [(1, 0), (8, 0), (10, 9)] {
        put(x, 1, z, WOOD_LOG);
        put(x, 2, z, TORCH);
    }
    for x in 11..19 {
        for z in 1..8 {
            for up in 1..4 {
                if z == 1 || matches!(x, 11 | 15 | 18) {
                    put(x, up, z, BRICK);
                }
            }
            put(x, 4, z, WOOD_PLANKS);
        }
    }
    put(13, 1, 3, TORCH);
    let at = |x: f32, up: f32, z: f32| [x0 as f32 + x, y as f32 + up, z0 as f32 + z];
    let stops = alloc::vec![Stop { from: at(10.5, 6.0, 17.5), to: at(9.0, 1.0, 4.0) }, Stop { from: at(6.5, 3.2, 13.5), to: at(4.5, 0.5, 5.0) }];
    Demo::of(Scene::Tour(stops))
}

/// Glass, gates, lamps and explosives on a paved place before the player.
pub fn workshop(s: &mut GameState) {
    use crate::block::*;
    let (px, _, pz) = s.player.position();
    let (x0, z0) = (px as i32 - 7, pz as i32 - 15);
    let y = (0..15).flat_map(|i| [s.sim.world.top(x0 + i, z0), s.sim.world.top(x0 + i, z0 + 11)]).max().unwrap_or(70);
    let w = &mut s.sim.world;
    for x in 0..15 {
        for z in 0..12 {
            let mut deep = y;
            while deep > 1 && !w.is_solid(x0 + x, deep, z0 + z) {
                w.set_block(x0 + x, deep, z0 + z, STONE);
                deep -= 1;
            }
            w.set_block(x0 + x, y, z0 + z, STONE);
            for above in 1..14 {
                if w.get_block(x0 + x, y + above, z0 + z) != AIR {
                    w.set_block(x0 + x, y + above, z0 + z, AIR);
                }
            }
        }
    }
    let mut put = |x: i32, up: i32, z: i32, id| w.set_block(x0 + x, y + up, z0 + z, id);
    // A glass house with a lamp in it.
    for x in 0..=4 {
        for z in 0..=4 {
            for up in 1..=4 {
                let edge = x == 0 || z == 0 || x == 4 || z == 4;
                let corner = (x == 0 || x == 4) && (z == 0 || z == 4);
                if up == 4 || edge {
                    put(x, up, z, if corner { WOOD_LOG } else { GLASS });
                }
            }
        }
    }
    put(2, 1, 2, BRICK);
    put(2, 2, 2, TORCH);
    // Two switches, an XOR gate, and lamps. Towards the player is south.
    for (x, id) in [(7, SWITCH_ON), (11, SWITCH)] {
        put(x, 1, 10, BATTERY);
        put(x, 1, 9, id);
        put(x, 1, 8, CABLE);
        put(x, 1, 7, CABLE);
    }
    for x in [8, 10] {
        put(x, 1, 7, CABLE);
    }
    put(9, 1, 7, gate_cell(GATE_XOR, 0, false));
    for z in 4..=6 {
        put(9, 1, z, CABLE);
    }
    for x in 7..=11 {
        put(x, 1, 3, if x % 2 == 1 { LAMP } else { CABLE });
        put(x, 1, 4, CABLE);
    }
    // All gates to look at, and a wall with charges.
    for (i, gate) in [GATE_AND, GATE_OR, GATE_NOT].into_iter().enumerate() {
        put(13, 1, 10 - i as i32 * 2, gate_cell(gate, 0, false));
    }
    for x in 6..=13 {
        for up in 1..=3 {
            put(x, up, 0, BRICK);
        }
    }
    put(10, 1, 1, CHARGE);
    put(12, 1, 1, CHARGE);
    s.player.move_to(x0 as f32 + 4.2, y as f32 + 2.6, z0 as f32 + 8.6);
    s.sim.circuit.light(&mut s.sim.world, [x0 + 10, y + 1, z0 + 1], 14.0);
}

/// Two equally deep cuts, one sheltered. Use the same digging and weather
/// as in play so the pictures also exercise the simulation.
pub fn trench(s: &mut GameState) -> Demo {
    use crate::block::*;
    use crate::weather::Kind;
    let (px, _, pz) = s.player.position();
    let (x, z) = (px as i32, pz as i32 - 6);
    let y = s.sim.world.top(x, z).clamp(crate::world::SEA_LEVEL + 5, 96);
    let w = &mut s.sim.world;
    for dx in -9..=9 {
        for dz in -8..=8 {
            w.set_block(x + dx, y - 6, z + dz, BEDROCK);
            for h in y - 5..=y {
                w.set_block(x + dx, h, z + dz, if h == y { GRASS } else { STONE });
            }
            for h in y + 1..=w.top(x + dx, z + dz) {
                w.set_block(x + dx, h, z + dz, AIR);
            }
        }
    }
    let from = [x as f32 - 2.5, y as f32 + 7.5, z as f32 + 8.5];
    let before = s.sim.bodies.cubes.len();
    for dx in [-4, -3, -2, 2, 3, 4] {
        for dz in -4..=3 {
            for h in [y, y - 1] {
                s.sim.dig([x + dx, h, z + dz], from);
            }
            if dx > 0 {
                s.sim.world.set_block(x + dx, y + 4, z + dz, GLASS);
            }
        }
    }
    // Leave the two trench floors visible after digging.
    s.sim.bodies.cubes.truncate(before);
    for dx in [1, 5] {
        for dz in [-4, 3] {
            for h in 1..=4 {
                s.sim.world.set_block(x + dx, y + h, z + dz, WOOD_LOG);
            }
        }
        for dz in -4..=3 {
            s.sim.world.set_block(x + dx, y + 4, z + dz, WOOD_PLANKS);
        }
    }
    super::camera::look(s, from, [x as f32 + 0.5, y as f32, z as f32]);
    s.sim.weather.set(1.0, Kind::Rain, 0.8, 0.0);
    s.sim.weather.brew(Kind::Rain, 120.0);
    s.sim.weather.settle();
    Demo::of(Scene::steps(move |s, second| {
        if second % 3 == 0 {
            let wet = |start| (start..start + 3).flat_map(|dx| (-4..=3).map(move |dz| (dx, dz)))
                .map(|(dx, dz)| (y - 1..=y).filter(|&h| s.sim.world.get_block(x + dx, h, z + dz) == WATER).count())
                .sum::<usize>();
            anyos_std::println!("forger: trench {}s open={} covered={}", second, wet(-4), wet(2));
        }
    }))
}

/// A dry pit and a pond in low land, equally deep and side by side.
pub fn pit(s: &mut GameState) -> Demo {
    use crate::block::*;
    use crate::world::SEA_LEVEL;
    let (px, _, pz) = s.player.position();
    let (x, z) = (px as i32, pz as i32 - 6);
    let w = &mut s.sim.world;
    for dx in -16..=16 {
        for dz in -12..=12 {
            for h in SEA_LEVEL - 8..=w.top(x + dx, z + dz).max(SEA_LEVEL) {
                let id = match h - SEA_LEVEL {
                    1.. => AIR,
                    0 => GRASS,
                    -2..=-1 => DIRT,
                    _ => STONE,
                };
                w.set_block(x + dx, h, z + dz, id);
            }
        }
    }
    for dz in -4..=3 {
        for h in SEA_LEVEL - 4..=SEA_LEVEL {
            (-11..=-5).for_each(|dx| w.set_block(x + dx, h, z + dz, WATER));
            (4..=10).for_each(|dx| w.set_block(x + dx, h, z + dz, AIR));
        }
    }
    let from = [x as f32 + 1.0, SEA_LEVEL as f32 + 9.0, z as f32 + 11.0];
    super::camera::look(s, from, [x as f32 + 2.0, SEA_LEVEL as f32 - 1.0, z as f32]);
    Demo::of(Scene::steps(|_, _| {}))
}
