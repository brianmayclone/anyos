//! A laboratory in a wooden room: three flasks with different contents, then
//! the page of the bench while acid meets lye, and acid on a rock outside.

use super::{Demo, Scene};
use crate::block::*;
use crate::lab::Deed;
use crate::state::GameState;

fn place(s: &GameState) -> [i32; 3] {
    let (x, _, z) = s.sim.world.spawn();
    let (x, z) = (x as i32, z as i32 - 10);
    [x, s.sim.world.height(x, z).max(66), z]
}

pub fn lab(s: &mut GameState) -> Demo {
    let [x, y, z] = place(s);
    let mut set = |c: [i32; 3], id| s.sim.world.set_block(x + c[0], y + c[1], z + c[2], id);
    for (i, k) in (-7..=7).flat_map(|i| (-7..=7).map(move |k| (i, k))) {
        (1..=12).for_each(|h| set([i, h, k], AIR));
        let inside = i.abs() <= 3 && k.abs() <= 3;
        set([i, 0, k], if inside { WOOD_PLANKS } else { GRASS });
        let edge = inside && (i.abs() == 3 || k == -3);
        if edge {
            (1..=3).for_each(|h| set([i, h, k], if i.abs() == 3 && k.abs() == 3 { WOOD_LOG } else if h == 2 && (i + k) % 2 == 0 { GLASS } else { WOOD_PLANKS }));
        }
        if inside && k < 2 {
            set([i, 4, k], WOOD_PLANKS);
        }
    }
    for i in -1..=1 {
        set([i, 1, -2], LAB);
    }
    set([-2, 1, -2], LAMP);
    set([5, 1, 1], STONE);
    set([5, 2, 1], GOLD_ORE);
    let mut work = |i: i32, deeds: &[(Deed, usize)]| {
        for &(deed, times) in deeds {
            (0..times).for_each(|_| {
                s.sim.labs.work(&s.sim.world, [x + i, y + 1, z - 2], deed);
            });
        }
    };
    work(-1, &[(Deed::Water, 5), (Deed::Add(ACID), 5), (Deed::Add(IRON), 6)]);
    work(0, &[(Deed::Water, 8), (Deed::Add(LYE), 3), (Deed::Burner(1), 1)]);
    work(1, &[(Deed::Water, 9), (Deed::Burner(2), 1)]);
    for id in [ACID, LYE, SULFUR, ASH, LIME, SALT, IRON, GOLD, FERTILIZER, SOAP] {
        (0..8).for_each(|_| {
            s.inventory.add_block(id);
        });
    }
    s.player.move_to(x as f32 + 0.5, y as f32 + 1.0, z as f32 + 0.35);
    (s.player.yaw, s.player.pitch) = (0.0, 0.32);
    Demo::of(Scene::always(|_, s, beat| self::work(s, beat.second)))
}

/// Look, then open the bench and mix, then go out with acid and fertilizer.
pub fn work(s: &mut GameState, second: u32) {
    let [x, y, z] = place(s);
    let bench = [x, y + 1, z - 2];
    match second {
        0..=11 => {}
        12..=23 => {
            if s.lab.is_none() {
                (s.backpack, s.lab) = (true, Some(bench));
                (0..4).for_each(|_| crate::session::work(s, Deed::Add(ACID)));
            }
        }
        24 => {
            if s.lab.take().is_some() {
                s.backpack = false;
                s.player.move_to(x as f32 + 5.2, y as f32 + 1.0, z as f32 + 4.6);
                s.player.pitch = 0.16;
                s.sim.tend([x + 5, y + 2, z + 1], ACID);
                s.sim.tend([x + 7, y, z - 1], FERTILIZER);
            }
        }
        _ => {}
    }
}
