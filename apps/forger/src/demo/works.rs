//! A wheel in a river that lights lamps, drives a belt and lifts somebody
//! up a tower.

use super::Demo;
use crate::block::{self, *};
use crate::circuit::AHEAD;
use crate::math::*;
use crate::physics::Cell;
use crate::state::GameState;
use crate::world::SEA_LEVEL;

/// Height of the axle and of everything that stands on the yard.
const Y: i32 = SEA_LEVEL + 1;
const FLOORS: [i32; 2] = [6, 11];

/// The place of the wheel, the way to the bank and the blocks to it.
#[derive(Clone, Copy, PartialEq)]
pub struct Yard {
    at: Cell,
    way: u8,
    bank: i32,
}

impl Yard {
    /// `l` goes from the wheel over the bank, `m` to the right of it.
    fn cell(&self, l: i32, y: i32, m: i32) -> Cell {
        let (a, b) = (AHEAD[self.way as usize], AHEAD[(self.way as usize + 1) % 4]);
        [self.at[0] + a[0] * l + b[0] * m, y, self.at[2] + a[2] * l + b[2] * m]
    }

    fn point(&self, l: f32, y: f32, m: f32) -> V3 {
        let (a, b) = (AHEAD[self.way as usize].map(|v| v as f32), AHEAD[(self.way as usize + 1) % 4].map(|v| v as f32));
        let middle = [self.at[0] as f32 + 0.5, Y as f32 + y, self.at[2] as f32 + 0.5];
        add(middle, add(scale(a, l), scale(b, m)))
    }
}

fn find(s: &GameState) -> Option<Yard> {
    let w = &s.sim.world;
    let (x0, z0) = w.start;
    (0..60_000i32).find_map(|i| {
        let (sin, cos) = sin_cos(i as f32 * 0.7 % 6.283);
        let r = i as f32 * 0.05;
        let (x, z) = (x0 + (sin * r) as i32, z0 + (cos * r) as i32);
        let flow = w.current(x, z);
        let along = flow[0].abs().max(flow[2].abs());
        if along < 1.2 || along < length(flow) * 0.93 || w.height(x, z) > SEA_LEVEL - 2 || w.site(x, z).is_some() {
            return None;
        }
        let ways = if flow[0].abs() > flow[2].abs() { [0, 2] } else { [1, 3] };
        ways.into_iter().find_map(|way| {
            let yard = Yard { at: [x, Y, z], way, bank: 0 };
            let ground = |l, m| {
                let [x, _, z] = yard.cell(l, 0, m);
                w.height(x, z)
            };
            let bank = (2..12).find(|&l| ground(l, 0) >= SEA_LEVEL)?;
            (ground(bank + 8, 0) < Y + 7 && ground(bank + 14, -3) < Y + 7).then_some(Yard { bank, ..yard })
        })
    })
}

pub fn works(s: &mut GameState) -> Demo {
    let Some(yard) = find(s) else {
        anyos_std::println!("forger: no river around");
        return Demo::of(super::Scene::Look);
    };
    s.sim.world.ensure_chunks_around(yard.at[0], yard.at[2], 4);
    build(s, yard);
    Demo::of(super::Scene::steps(move |s, second| act(s, yard, second)))
}

fn build(s: &mut GameState, yard: Yard) {
    let w = &mut s.sim.world;
    let mut set = |l: i32, y: i32, m: i32, id: block::Id| {
        let [x, y, z] = yard.cell(l, y, m);
        w.set_block(x, y, z, id);
    };
    let n = yard.bank;
    // A yard on the bank, and a jetty to the wheel.
    for l in n - 1..n + 18 {
        for m in -7..=8 {
            (Y..Y + 20).for_each(|y| set(l, y, m, AIR));
            set(l, Y - 1, m, if l < n + 1 { WOOD_PLANKS } else { COBBLESTONE });
            set(l, Y - 2, m, STONE);
        }
    }
    for l in 1..n {
        (-1..=1).for_each(|m| set(l, Y - 1, m, WOOD_PLANKS));
    }
    set(0, Y, 0, WATER_WHEEL);
    (1..=n + 10).for_each(|l| set(l, Y, 0, CABLE));
    // Lamps, a belt around a corner, a lift beside a tower.
    for l in [n + 1, n + 7] {
        set(l, Y, -1, LAMP);
    }
    let faces = |way: u8| block::set_cell(Set { item: BELT, direction: way & 3, second: false, open: false });
    (n + 1..n + 9).for_each(|l| set(l, Y, 2, faces(yard.way)));
    (2..7).for_each(|m| set(n + 9, Y, m, faces(yard.way + 1)));
    set(n + 3, Y, 1, CABLE);
    set(n + 10, Y, -1, CABLE);
    for l in [n + 10, n + 11] {
        for m in [-3, -2] {
            set(l, Y, m, LIFT);
        }
    }
    for l in n + 12..n + 17 {
        for m in -5..=0 {
            for floor in FLOORS {
                set(l, Y + floor, m, WOOD_PLANKS);
            }
            if (l == n + 12 || l == n + 16) && (m == -5 || m == 0) {
                (0..FLOORS[1]).for_each(|y| set(l, Y + y, m, BRICK));
            }
        }
    }
    set(n + 15, Y + FLOORS[0] + 1, -4, TORCH);
    set(n + 15, Y + FLOORS[1] + 1, -4, TORCH);
}

/// Look from one place of the yard to another.
fn look(s: &mut GameState, yard: Yard, from: V3, to: V3) {
    let (from, to) = (yard.point(from[0], from[1], from[2]), yard.point(to[0], to[1], to[2]));
    s.player.set_flying(true);
    s.player.move_to(from[0], from[1], from[2]);
    turn(s, sub(to, add(from, [0.0, 1.6, 0.0])));
}

fn turn(s: &mut GameState, way: V3) {
    s.player.yaw = atan2(way[0], -way[2]);
    s.player.pitch = atan2(-way[1], length([way[0], 0.0, way[2]]));
}

pub(super) fn act(s: &mut GameState, yard: Yard, second: u32) {
    let n = yard.bank as f32;
    if second > 14 {
        for (k, id) in [IRON_ORE, COAL_ORE, GOLD_ORE].into_iter().enumerate() {
            let at = yard.point(n + 1.2 + k as f32 * 0.5, 1.6, 2.0);
            s.sim.bodies.drop_item(id, at);
        }
    }
    match second {
        0..=11 => look(s, yard, [2.6, 0.4, 5.2], [0.0, 0.3, 0.0]),
        12..=17 => look(s, yard, [-5.5, 5.0, 8.5], [n + 5.0, 0.5, -0.5]),
        18..=26 => look(s, yard, [n + 5.5, 1.5, 5.6], [n + 7.0, 0.8, 2.0]),
        27 => {
            // Onto the platform, on the own feet.
            look(s, yard, [n + 10.5, 1.02, -2.5], [n + 14.0, 1.0, -2.5]);
            s.player.set_flying(false);
        }
        30 | 37 => {
            s.player.pitch = -0.6;
            let goes = crate::session::lift(s);
            anyos_std::println!("forger: lift goes={} from {:?}", goes, s.sim.machines.lifts.heights());
            turn(s, sub(yard.point(3.0, -0.6, 0.6), yard.point(0.0, 0.0, 0.0)));
        }
        42.. => look(s, yard, [n + 1.5, 3.4, -5.5], [n + 11.5, 5.0, -2.0]),
        _ => {}
    }
    if second % 5 == 0 {
        let (_, y, _) = s.player.position();
        anyos_std::println!("forger: works running={} lifts={:?} feet={} items={}", s.sim.world.running.len(), s.sim.machines.lifts.heights(), y, s.sim.bodies.lying().count());
    }
}
