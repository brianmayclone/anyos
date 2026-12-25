//! An old tower, the chamber below it, its chest and the map from it.

use super::Demo;
use crate::land::Kind;
use crate::math::*;
use crate::state::GameState;

pub fn crypt(s: &mut GameState) -> Demo {
    let (x0, z0) = s.sim.world.start;
    let near = |x: i32, z: i32| s.sim.world.site(x0 + x * 192, z0 + z * 192).filter(|p| p.kind == Kind::Tower);
    let all = (-14i32..=14).flat_map(|z| (-14i32..=14).map(move |x| (x, z)));
    let Some(site) = all.filter_map(|(x, z)| near(x, z)).min_by_key(|p| (p.pos[0] - x0).pow(2) + (p.pos[2] - z0).pow(2)) else {
        anyos_std::println!("forger: no tower around");
        return Demo::of(super::Scene::Look);
    };
    s.sim.world.ensure_chunks_around(site.pos[0], site.pos[2], 3);
    Demo::of(super::Scene::Crypt(site.pos))
}

pub(super) fn act(s: &mut GameState, [x, h, z]: [i32; 3], second: u32) {
    // Where one stands, and what one looks at, from the middle of the tower.
    let (from, to) = match second {
        0..=9 => ([9.5, 2.0, 15.5], [0.0, 5.0, 0.0]),
        10..=14 => ([0.5, 1.0, 2.6], [0.5, -4.0, -6.0]),
        15..=19 => ([1.5, -9.0, -11.5], [0.0, -7.6, -18.5]),
        20..=30 => ([0.9, -8.4, -15.9], [0.5, -7.6, -18.5]),
        31..=42 => ([0.9, -8.4, -15.9], [0.5, -7.6, -18.5]),
        _ => ([8.5, 6.0, 14.5], [-10.0, 0.0, -30.0]),
    };
    let at = |p: V3| [x as f32 + p[0], h as f32 + p[1], z as f32 + p[2]];
    let (from, to) = (at(from), at(to));
    s.player.set_flying(true);
    s.player.move_to(from[0], from[1], from[2]);
    let way = sub(to, add(from, [0.0, 1.6, 0.0]));
    s.player.yaw = atan2(way[0], -way[2]);
    s.player.pitch = atan2(-way[1], length([way[0], 0.0, way[2]]));
    if second == 26 {
        let opened = crate::session::touch(s, [x, h - 8, z - 19]);
        anyos_std::println!("forger: chest opened={} charts={}", opened, s.sim.charts.values().map(|c| c.len()).sum::<usize>());
        // Sometimes there is no map in it.
        let me = crate::session::own(s);
        for n in 0..3 {
            s.sim.show_way(me, [x, h, z], n);
        }
    }
    if second == 32 {
        s.sheet = Some(crate::ui::chart::Sheet::new(&s.sim.world, crate::session::place(s)));
    }
    if second == 43 {
        s.sheet = None;
    }
}
