//! The third chapter by itself: villages are supplied, water climbs to two
//! of them, houses are built and a storm blows over.

use core::sync::atomic::{AtomicU32, Ordering};

use super::{lastrail, Demo};
use crate::block::{self, Set};
use crate::life::Species;
use crate::math::*;
use crate::physics::Cell;
use crate::state::GameState;
use crate::story::tasks::Need;
use crate::story::Taker;
use crate::world::SEA_LEVEL;

/// The task that was told of, and the seconds since work on it began.
static TOLD: AtomicU32 = AtomicU32::new(99);
static SINCE: AtomicU32 = AtomicU32::new(0);
/// Until this second the picture stays as it is.
static HOLD: AtomicU32 = AtomicU32::new(0);

/// Begins after the timetable, before the houses, or before the storm.
pub fn third_chapter(s: &mut GameState, from: &str) -> Demo {
    let demo = lastrail::first_chapter(s);
    if let Some(c) = &mut s.campaign {
        let mut told = c.story.pack();
        // The coal and the rails went to the village.
        let done = (0..16).filter(|n| ![6, 10, 11].contains(n)).chain([18]);
        let later: &[u8] = match from {
            "--story=water" => &[19, 20],
            "--story=houses" => &[19, 20, 21, 22, 23],
            "--story=storm" => &[19, 20, 21, 22, 23, 26, 27, 28, 29],
            _ => &[],
        };
        for n in done.chain(later.iter().map(|n| *n as usize)) {
            told[n / 8] |= 1 << (n % 8);
        }
        (told[16], told[17], told[18]) = (1, 1, later.contains(&22) as u8);
        c.story = crate::story::Story::unpack(&told).unwrap_or_default();
        c.tale = None;
    }
    demo
}

fn look_at(s: &mut GameState, from: V3, to: V3) {
    s.player.set_flying(true);
    s.player.move_to(from[0], from[1], from[2]);
    let way = sub(to, from);
    s.player.yaw = atan2(way[0], -way[2]);
    s.player.pitch = -atan2(way[1] - crate::player::EYE_HEIGHT, length([way[0], 0.0, way[2]]));
}

/// Do what a task of this chapter wants. False for all others, and until
/// somebody has told of it.
pub(super) fn work(s: &mut GameState, second: u32, number: u8, needs: &'static [Need], told: bool) -> bool {
    if second < HOLD.load(Ordering::Relaxed) {
        return true;
    }
    let mine = |n: &Need| matches!(n, Need::Supply(..) | Need::Water(_) | Need::Homes(_) | Need::Storm);
    if !needs.iter().any(mine) || !told && TOLD.load(Ordering::Relaxed) != number as u32 {
        return false;
    }
    if TOLD.swap(number as u32, Ordering::Relaxed) != number as u32 {
        SINCE.store(second, Ordering::Relaxed);
        // Leave the words on the picture for a moment.
        return true;
    }
    let since = second - SINCE.load(Ordering::Relaxed);
    if since < 5 {
        return true;
    }
    let Some(c) = &s.campaign else { return true };
    let left = needs.iter().enumerate().find(|(i, n)| {
        let all = n.goods().map_or(1, |g| g.2);
        c.story.handed(number, *i) < all
    });
    match left.map(|l| *l.1) {
        Some(Need::Supply(stop, id, n)) => supply(s, second, stop, id, n),
        Some(Need::Water(stop)) => water(s, second, stop),
        Some(Need::Homes(n)) => homes(s, since, n as i32),
        Some(Need::Storm) => storm(s, since),
        _ => {}
    }
    true
}

fn supply(s: &mut GameState, second: u32, stop: i32, id: block::Id, n: u16) {
    while s.inventory.count(id) < n {
        s.inventory.add_block(id);
    }
    let Some([x, y, z]) = s.sim.world.lines.village(stop) else { return };
    let lines = &s.sim.world.lines;
    let local = s.sim.life.creatures.iter().find(|c| c.species == Species::Villager && c.mind.home.is_some_and(|h| lines.at_stop(h.address.0) == Some(stop)));
    let Some((who, p)) = local.map(|c| (c.id, c.pos)) else {
        s.player.set_flying(false);
        return s.player.move_to(x as f32 + 0.5, y as f32 + 1.0, z as f32 + 5.5);
    };
    s.player.move_to(p[0], p[1] + 0.1, p[2] + 2.4);
    (s.player.yaw, s.player.pitch) = (0.0, 0.0);
    let waits = s.campaign.as_ref().is_some_and(|c| c.story.business(Taker::Stop(stop), |_| 0).is_some());
    if second % 2 == 0 && waits {
        crate::campaign::speak(s, who);
        anyos_std::println!("forger: supplied stop {} with {}", stop, block::name(id));
    }
}

/// The nearest running water, and the way from there to the well.
fn water(s: &mut GameState, second: u32, stop: i32) {
    let Some([x, h, z]) = s.sim.world.lines.village(stop) else { return };
    let tap = [x + 4, h + 1, z + 3];
    let middle = crate::sim::middle;
    let world = &mut s.sim.world;
    let beside = |c: &&Cell| (c[0] - x).abs() < 220 && (c[2] - z).abs() < 220;
    let ram = world.machines.iter().filter(beside).copied().find(|c| world.get_block(c[0], c[1], c[2]) == block::RAM);
    if ram.is_none() {
        let flows = |w: &crate::world::World, x: i32, z: i32| length(w.current(x, z)) > 0.4 && w.height(x, z) < SEA_LEVEL;
        let river = (4..200).step_by(2).flat_map(|r| (0..64).map(move |i| (r, i as f32 * 0.0982))).map(|(r, a)| {
            let (sn, cs) = sin_cos(a);
            [x + (cs * r as f32) as i32, z + (sn * r as f32) as i32]
        });
        let Some([rx, rz]) = river.into_iter().find(|c| flows(world, c[0], c[1])) else { return };
        world.ensure_chunks_around((x + rx) / 2, (z + rz) / 2, ((x - rx).abs().max((z - rz).abs()) / 32 + 2).min(8));
        let mut put = |c: Cell, id| world.set_block(c[0], c[1], c[2], id);
        put([rx, SEA_LEVEL + 1, rz], block::RAM);
        // Along the ground, up and down with it.
        let mut at = [rx, SEA_LEVEL + 1, rz];
        for _ in 0..400 {
            let step = if at[0] != tap[0] { [(tap[0] - at[0]).signum(), 0] } else { [0, (tap[2] - at[2]).signum()] };
            let next = [at[0] + step[0], at[2] + step[1]];
            if (next[0], next[1]) == (tap[0], tap[2]) {
                (at[1].min(tap[1])..=at[1].max(tap[1])).for_each(|y| world.set_block(at[0], y, at[2], block::PIPE));
                break;
            }
            let y = (world.height(next[0], next[1]) + 1).max(SEA_LEVEL + 1);
            // Up in the old column, down in the new one.
            (at[1]..=y).for_each(|y| if world.get_block(at[0], y, at[2]) != block::RAM { world.set_block(at[0], y, at[2], block::PIPE) });
            (y..=y.max(at[1])).for_each(|y| world.set_block(next[0], y, next[1], block::PIPE));
            at = [next[0], y, next[1]];
        }
        anyos_std::println!("forger: a ram at {} {} for stop {}", rx, rz, stop);
        let ram = middle([rx, SEA_LEVEL + 1, rz]);
        HOLD.store(second + 9, Ordering::Relaxed);
        return look_at(s, add(ram, [3.2, 0.6, 3.0]), ram);
    }
    if world.get_block(tap[0], tap[1], tap[2]) != block::TAP {
        world.set_block(tap[0], tap[1], tap[2], block::TAP);
        HOLD.store(second + 9, Ordering::Relaxed);
    }
    look_at(s, add(middle(tap), [1.8, 0.4, -2.6]), middle(tap));
}

fn homes(s: &mut GameState, since: u32, n: i32) {
    let Some([x, h, z]) = s.sim.world.lines.village(0) else { return };
    let built = (since as i32 - 5) / 2;
    if built <= n {
        for i in 0..built.min(n) {
            hut(&mut s.sim.world, [x - 32 + i % 4 * 20 + i / 4 * 2, h, z - 34 - i / 4 * 13], i);
        }
    }
    look_at(s, [x as f32 - 6.0 + since as f32 * 0.3, h as f32 + 9.0, z as f32 - 17.0], [x as f32, h as f32 + 1.0, z as f32 - 38.0]);
}

/// A small house with its door to the south.
fn hut(world: &mut crate::world::World, [x, h, z]: Cell, n: i32) {
    let wall = [block::BRICK, block::WOOD_PLANKS, block::CLAY][n as usize % 3];
    let mut put = |dx: i32, y: i32, dz: i32, id| {
        if world.get_block(x + dx, h + y, z + dz) != id {
            world.set_block(x + dx, h + y, z + dz, id);
        }
    };
    for (dx, dz) in (-4i32..=4).flat_map(|a| (-4i32..=6).map(move |b| (a, b))) {
        let inside = dx.abs() <= 3 && dz.abs() <= 3;
        (-4..0).for_each(|y| put(dx, y, dz, block::DIRT));
        put(dx, 0, dz, if inside { block::WOOD_PLANKS } else { block::GRASS });
        for y in 1..=8 {
            let edge = inside && (dx.abs() == 3 || dz.abs() == 3);
            let window = (dx.abs() == 3 && dz.abs() == 1 || dz == -3 && dx.abs() == 1) && y == 2;
            let door = dx == 0 && dz == 3 && y < 3;
            // A roof with its ridge along z.
            let roof = dz.abs() <= 4 && (y == 7 - dx.abs() || y == 6 - dx.abs() && y > 3);
            let id = match () {
                _ if roof => if n % 2 == 0 { block::WOOD_LOG } else { block::BRICK },
                _ if door => continue,
                _ if window => block::GLASS,
                _ if edge && y < 7 - dx.abs() => wall,
                _ if (dx, y, dz) == (2, 1, 2) => block::TORCH,
                _ if dx == -2 && y == 1 && (dz == 0 || dz == -1) => continue,
                _ => block::AIR,
            };
            put(dx, y, dz, id);
        }
    }
    let set = |item, direction, second| block::set_cell(Set { item, direction, second, open: false });
    put(0, 1, 3, set(block::DOOR, 0, false));
    put(0, 2, 3, set(block::DOOR, 0, true));
    put(-2, 1, 0, set(block::BED, 0, false));
    put(-2, 1, -1, set(block::BED, 0, true));
}

fn storm(s: &mut GameState, since: u32) {
    use crate::campaign::{BLOWS, CALM};
    let Some([x, h, z]) = s.sim.world.lines.village(0) else { return };
    look_at(s, [x as f32 + 2.0, h as f32 + 3.0, z as f32 + 16.0], [x as f32 - 3.0, h as f32 + 2.0, z as f32]);
    if let Some(c) = &mut s.campaign {
        // Nobody wants to watch the clouds for eight minutes.
        if since > 8 && c.storm.since < CALM - 63.0 {
            c.storm.since = CALM - 63.0;
        } else if since > 120 && c.storm.since < CALM + BLOWS - 10.0 {
            c.storm.since = CALM + BLOWS - 10.0;
        }
    }
}
