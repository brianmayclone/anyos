//! The village next to where players begin, its power and its people.

use super::{Demo, Scene, Stop};
use crate::state::GameState;

/// The village next to where players begin: around it, or at the first
/// railway station.
fn nearest_village(s: &GameState) -> Option<crate::land::Site> {
    let world = &s.sim.world;
    let (x0, z0) = world.start;
    let around = (0..49).filter_map(|i| world.village(x0 + (i % 7 - 3) * 192, z0 + (i / 7 - 3) * 192));
    let near = around.min_by_key(|p| (p.pos[0] - x0).abs() + (p.pos[2] - z0).abs());
    near.or_else(|| {
        let [x, _, z] = world.lines.home()?;
        (0..5).find_map(|i| world.village(x, z - i * 15))
    })
}

/// The well of the nearest village, and a house with a hole in it.
pub fn village(s: &mut GameState) -> Demo {
    let (x0, z0) = s.sim.world.start;
    let site = nearest_village(s);
    let [x, h, z] = site.map_or([x0, 70, z0], |p| p.pos);
    s.sim.world.ensure_chunks_around(x, z, 3);
    if let Some(house) = site.and_then(|p| crate::land::houses(&p).next()) {
        let [bx, by, bz] = house.bed();
        for (dx, dy, dz) in (0..9 * 5 * 3).map(|i| (i % 9 - 4, i / 9 % 5, -(i / 45) - 2)) {
            s.sim.world.set_block(bx + dx, by + dy, bz + dz, crate::block::AIR);
        }
    }
    // In reach from both places.
    for (dx, dz) in [(-1, -9), (-5, 2)] {
        let ground = s.sim.world.height(x + dx, z + dz);
        s.sim.world.set_block(x + dx, ground + 1, z + dz, crate::block::WORKBENCH);
    }
    let at = |dx: f32, up: f32, dz: f32| [x as f32 + dx, h as f32 + up, z as f32 + dz];
    let stops = alloc::vec![Stop { from: at(1.0, 4.5, -11.0), to: at(4.0, 1.5, 4.0) }, Stop { from: at(-7.0, 3.2, 3.5), to: at(3.0, 1.2, 0.0) }];
    Demo::of(Scene::Tour(stops))
}

/// The nearest village on a line of its own, with generators beside it.
pub fn grid(s: &mut GameState) -> Demo {
    let demo = village(s);
    if let Some([x, h, z]) = nearest_village(s).map(|p| p.pos) {
        let mut set = |dx: i32, dz: i32, id| s.sim.world.set_block(x + dx, h + 1, z + dz, id);
        set(1, -5, crate::block::STATION);
        for i in 2..=7 {
            set(i, -5, crate::block::CABLE);
            set(i, -6, if i < 7 { crate::block::fueled(crate::block::TANK) } else { crate::block::LAMP });
        }
    }
    demo
}

/// A talk with somebody in the nearest village, with goods to swap.
pub fn talk(s: &mut GameState) -> Demo {
    village(s);
    let site = nearest_village(s);
    if let Some([x, h, z]) = site.map(|p| p.pos) {
        s.player.move_to(x as f32 + 3.5, h as f32 + 1.0, z as f32 + 3.5);
    }
    for id in crate::inventory::MATERIALS {
        for _ in 0..40 {
            s.inventory.add_block(id);
        }
    }
    Demo::of(Scene::always(|demo, s, beat| demo.converse(s, beat.second)))
}

impl Demo {
    /// Go to somebody, ask, ask again to swap.
    fn converse(&mut self, s: &mut GameState, second: u32) {
        let (x, y, z) = s.player.position();
        let far = |c: &crate::life::Creature| crate::math::length(crate::math::sub(c.pos, [x, y, z]));
        let people = s.sim.life.creatures.iter().filter(|c| c.species == crate::life::Species::Villager);
        let Some(near) = people.min_by(|a, b| far(a).total_cmp(&far(b))) else { return };
        let (at, away) = (near.pos, far(near));
        if away > 3.5 {
            s.player.move_to(at[0], at[1], at[2] - 2.2);
        }
        let (px, py, pz) = s.player.position();
        let way = crate::math::sub([at[0], at[1] + 1.4, at[2]], [px, py + 1.6, pz]);
        s.player.yaw = crate::math::atan2(way[0], -way[2]);
        s.player.pitch = crate::math::atan2(-way[1], crate::math::length([way[0], 0.0, way[2]]));
        if second / 5 != self.stage && second > 3 && !self.by_hand && crate::session::speak(s) {
            self.stage = second / 5;
            anyos_std::println!("forger: spoke, {} favours done, tasks {:b}", s.goals.favours, s.goals.done);
        }
    }
}
