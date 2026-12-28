//! Rafts and carts, alone and with a passenger.

use super::{Demo, Scene};
use crate::math::*;
use crate::physics::Cell;
use crate::state::GameState;

/// Which way a craft goes. Seconds from the start of the scene.
#[derive(PartialEq, Clone, Copy)]
pub struct Cruise {
    helm: Cell,
    right: (u32, u32),
    left: (u32, u32),
    end: u32,
    /// Look at the craft from outside in the end.
    show: bool,
}

fn look_at(s: &mut GameState, at: V3) {
    let (x, y, z) = s.player.eye_position();
    let way = sub(at, [x, y, z]);
    s.player.yaw = atan2(way[0], -way[2]);
    s.player.pitch = atan2(-way[1], length([way[0], 0.0, way[2]]));
}

impl Demo {
    /// Take the wheel after three seconds, go ahead, in bends, and get off.
    /// Whoever has opened the world waits for a passenger first.
    pub(super) fn cruise(&mut self, s: &mut GameState, now: u32, cruise: Cruise) {
        let mut second = now.wrapping_sub(self.begin) / 1000;
        let riders = s.sim.bodies.riding(crate::net::server::HOST).and_then(|(b, _)| b.craft.as_ref()).map_or(0, |c| c.riders.len());
        if s.session.online() && second > 3 && self.stage == 3 && riders < 2 {
            self.begin = now.wrapping_sub(3000);
            second = 3;
        }
        if second != self.stage && second % 3 == 0 && second <= cruise.end + 6 {
            if second == 3 && !self.by_hand {
                anyos_std::println!("forger: boards {}", crate::session::touch(s, cruise.helm));
            }
            self.stage = second;
            let (x, y, z) = s.player.position();
            anyos_std::println!("forger: second {} at {} {} {} aboard {} riders {}", second, x as i32, y as i32, z as i32, s.player.seat.is_some(), riders);
        }
        if let Some(ship) = s.sim.bodies.moored.ships.first().filter(|_| cruise.show && now % 400 < 20) {
            let [x, y, z] = ship.body.moved.map(|v| (v * 100.0) as i32);
            let up = ship.body.turn.apply([0.0, 1.0, 0.0]);
            let tilt = atan2(sqrt(up[0] * up[0] + up[2] * up[2]), up[1]) * 57.3;
            anyos_std::println!("forger: at anchor {} {} {} cm, tilt {}", x, y, z, tilt as i32);
        }
        if self.by_hand {
            return;
        }
        let p = &mut s.player;
        p.forward = (4..cruise.end).contains(&second);
        p.right = (cruise.right.0..=cruise.right.1).contains(&second);
        p.left = (cruise.left.0..=cruise.left.1).contains(&second);
        if second == cruise.end + 2 && p.seat.is_some() {
            p.jump = true;
        }
        if cruise.show && second == cruise.end + 5 && !p.is_flying() {
            // From the side and a little above, where the helm now is.
            let [x, y, z] = [p.position().0, p.position().1, p.position().2];
            p.jump = false;
            p.set_flying(true);
            p.move_to(x + 9.0, y + 5.0, z + 8.0);
            look_at(s, [x, y + 3.0, z - 1.0]);
        }
    }

    pub fn passenger() -> Demo {
        Demo::of(Scene::always(|demo, s, beat| demo.go_aboard(s, beat.second)))
    }

    /// Walk to the craft of the host, step on it, look around.
    pub(super) fn go_aboard(&mut self, s: &mut GameState, second: u32) {
        let (x, y, z) = s.player.eye_position();
        let far = |at: &V3| length(sub(*at, [x, y, z]));
        // Its nearest block.
        let craft = s.sim.bodies.bodies.iter().filter(|b| b.craft.is_some() || b.parts.iter().any(|p| p.1 == crate::block::HELM));
        let craft = craft.flat_map(|b| b.parts.iter().map(|part| b.place(part.0))).min_by(|a, b| far(a).total_cmp(&far(b)));
        let aboard = s.player.seat.is_some();
        if second != self.stage && second % 3 == 0 {
            self.stage = second;
            let (x, y, z) = s.player.position();
            anyos_std::println!("forger: passenger at {} {} {} aboard {} craft {}", x as i32, y as i32, z as i32, aboard, craft.is_some());
        }
        s.player.forward = false;
        if let Some(at) = craft.filter(|_| !aboard) {
            look_at(s, at);
            s.player.forward = !crate::session::join_craft(s);
        }
    }
}

/// A cart on a road with a step, north of the start.
pub fn cart(s: &mut GameState) -> Demo {
    use crate::block::*;
    let (x0, z0) = s.sim.world.start;
    s.sim.world.ensure_chunks_around(x0, z0 - 24, 4);
    let z0 = z0 - 9;
    let y = (-9..=9).flat_map(|x| (-44..=9).step_by(3).map(move |z| (x, z))).map(|(x, z)| s.sim.world.top(x0 + x, z0 + z)).max().unwrap_or(70);
    let w = &mut s.sim.world;
    for (x, z) in (-9..=9i32).flat_map(|x| (-44..=9).map(move |z| (x, z))) {
        for deep in (1..y).rev().take(40) {
            if !w.is_solid(x0 + x, deep, z0 + z) {
                w.set_block(x0 + x, deep, z0 + z, DIRT);
            }
        }
        w.set_block(x0 + x, y, z0 + z, if x.abs() < 4 { COBBLESTONE } else { GRASS });
        for above in 1..20 {
            let step = above == 1 && (-16..=-11).contains(&z) && x.abs() < 6;
            let id = if step { STONE } else { AIR };
            if w.get_block(x0 + x, y + above, z0 + z) != id {
                w.set_block(x0 + x, y + above, z0 + z, id);
            }
        }
    }
    let mut put = |x: i32, up: i32, z: i32, id| w.set_block(x0 + x, y + up, z0 + z, id);
    for (x, z) in (-1..=1).flat_map(|x| (0..4).map(move |z| (x, z))) {
        put(x, 2, z, WOOD_PLANKS);
    }
    for (x, z) in [(-1, 0), (1, 0), (-1, 3), (1, 3)] {
        put(x, 1, z, WHEEL);
    }
    put(0, 3, 1, HELM);
    s.player.move_to(x0 as f32 + 0.5, y as f32 + 3.0, z0 as f32 + 2.8);
    (s.player.yaw, s.player.pitch) = (0.0, 0.7);
    sail(Cruise { helm: [x0, y + 3, z0 + 1], right: (10, 10), left: (12, 12), end: 15, show: false })
}

pub fn ship(s: &mut GameState) -> Demo {
    sail(rigged(s))
}

/// The raft with a mast, cloth across the course and more along the keel.
fn rigged(s: &mut GameState) -> Cruise {
    use crate::block::*;
    let mut cruise = afloat(s);
    (cruise.show, cruise.end, cruise.right, cruise.left) = (true, 7, (5, 5), (6, 6));
    let [x, y, z] = cruise.helm;
    // Up into the cloth.
    s.player.pitch = -0.4;
    let cloth = |direction| set_cell(Set { item: SAIL, direction, second: false, open: false });
    let mut set = |i: i32, up: i32, j: i32, id| s.sim.world.set_block(x + i, y + up, z + j, id);
    // The bow, and a lower deck on both sides.
    for i in -1..=1 {
        set(i, -1, -3, WOOD_PLANKS);
    }
    set(0, -1, -4, WOOD_LOG);
    for up in 0..=8 {
        set(0, up, -2, WOOD_LOG);
    }
    for (i, up) in (-2..=2).flat_map(|i| (3..=6).map(move |up| (i, up))) {
        set(i, up, -3, cloth(0));
    }
    for (j, up) in [(-1, 3), (0, 3), (1, 3), (-1, 4), (0, 4), (1, 4), (-1, 5), (0, 5), (-1, 6)] {
        set(0, up, j, cloth(1));
    }
    cruise
}

/// The ship where it was built, left alone at once.
pub fn anchor(s: &mut GameState) -> Demo {
    sail(Cruise { end: 4, ..rigged(s) })
}

pub fn raft(s: &mut GameState) -> Demo {
    sail(afloat(s))
}

fn sail(cruise: Cruise) -> Demo {
    Demo::of(Scene::always(move |demo, s, beat| demo.cruise(s, beat.now, cruise)))
}

/// A raft with a cabin on the nearest open water.
fn afloat(s: &mut GameState) -> Cruise {
    use crate::block::*;
    let (x0, z0) = s.sim.world.start;
    let y = crate::world::SEA_LEVEL;
    let mut at = [x0, y, z0];
    'search: for r in 1i32..24 {
        for (dx, dz) in (-r..=r).flat_map(|dx| (-r..=r).map(move |dz| (dx, dz))).filter(|(dx, dz)| dx.abs() == r || dz.abs() == r) {
            let (x, z) = (x0 + dx * 12, z0 + dz * 12);
            s.sim.world.ensure_chunks_around(x, z, 2);
            let w = &s.sim.world;
            if (-2..=2).all(|i| (-6..=1).all(|j| w.get_block(x + i * 4, y, z + j * 4) == WATER && w.get_block(x + i * 4, y - 1, z + j * 4) == WATER)) {
                at = [x, y, z];
                break 'search;
            }
        }
    }
    let [x, y, z] = at;
    for (i, j) in (-2..=2).flat_map(|i| (-3..=3).map(move |j| (i, j))) {
        s.sim.world.set_block(x + i, y, z + j, if i.abs() == 2 { WOOD_LOG } else { WOOD_PLANKS });
    }
    for (i, up, j, id) in [(-2, 1, -3, TORCH), (2, 1, -3, TORCH), (0, 1, -1, HELM), (-2, 1, 3, WOOD_LOG), (2, 1, 3, WOOD_LOG), (-2, 2, 3, LAMP), (2, 2, 3, LAMP), (-1, 1, 3, WOOD_PLANKS), (0, 1, 3, WOOD_PLANKS), (1, 1, 3, WOOD_PLANKS)] {
        s.sim.world.set_block(x + i, y + up, z + j, id);
    }
    s.player.move_to(x as f32 + 0.5, y as f32 + 1.0, z as f32 + 0.9);
    (s.player.yaw, s.player.pitch) = (0.0, 0.22);
    Cruise { helm: [x, y + 1, z - 1], right: (9, 11), left: (14, 15), end: 24, show: false }
}
