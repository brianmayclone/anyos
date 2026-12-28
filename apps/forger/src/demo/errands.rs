//! Tasks beside the story, one after the other: pages in old places, a yard
//! with sheep, a school, a raft on deep water and a dive below it.

use super::{lastrail, Demo, Scene};
use crate::block::*;
use crate::land::hoard::Chart;
use crate::land::Kind;
use crate::life::Species;
use crate::math::*;
use crate::net::server::HOST;
use crate::physics::Cell;
use crate::state::GameState;
use crate::story::diary::{entries, Entry};
use crate::story::tasks::Need;
use crate::world::SEA_LEVEL;

pub fn errands(s: &mut GameState) -> Demo {
    let mut demo = lastrail::first_chapter(s);
    demo.scene = Scene::each(work);
    if let Some(c) = &mut s.campaign {
        let mut told = c.story.pack();
        (0..=44).for_each(|n: usize| told[n / 8] |= 1 << (n % 8));
        told[16..20].fill(1);
        told.truncate(16 + 9 + 5);
        c.story = crate::story::Story::unpack(&told).unwrap_or_default();
    }
    demo
}

pub(super) fn look(s: &mut GameState, from: V3, to: V3) {
    let way = sub(to, add(from, [0.0, 1.6, 0.0]));
    super::fog::stand(s, from, atan2(way[0], -way[2]), atan2(-way[1], length([way[0], 0.0, way[2]])));
}

/// Hear of the next old place and go there.
fn visit(s: &mut GameState, temple: bool) {
    let known = s.sim.charts.get(&HOST).cloned().unwrap_or_default();
    let from = s.sim.world.lines.home().unwrap_or_default();
    let of = s.sim.world.lines.of;
    let found = (0..12).filter_map(|n| crate::land::hoard::next(of, from, &known, n)).find(|c| (c.kind == Kind::Temple) == temple);
    let Some(chart) = found else { return anyos_std::println!("forger: errands no place") };
    s.sim.learn_way(HOST, Chart { seen: false, ..chart });
    let at = chart.at.map(|v| v as f32 + 0.5);
    look(s, add(at, [11.0, 7.0, 11.0]), add(at, [0.0, 3.0, 0.0]));
}

/// Level ground beside the first village.
fn level(s: &mut GameState, [x, y, z]: Cell, id: Id) {
    for (i, k) in (-9..=9).flat_map(|i| (-7..=7).map(move |k| (i, k))) {
        for h in 0..12 {
            s.sim.world.set_block(x + i, y + h, z + k, AIR);
        }
        for h in 1..5 {
            s.sim.world.set_block(x + i, y - h, z + k, if h == 1 { id } else { DIRT });
        }
    }
}

fn yard(s: &mut GameState, at: Cell) {
    level(s, at, GRASS);
    let [x, y, z] = at;
    let mut put = |i: i32, k: i32, id| s.sim.put([x + i, y, z + k], id, [0.0, 0.0, -1.0]);
    for i in -8..=8 {
        put(i, -6, FENCE);
        put(i, 6, FENCE);
    }
    for k in -5..=5 {
        put(-8, k, FENCE);
        put(8, k, FENCE);
    }
    for i in 0..6 {
        put(i - 3, -4, HAY);
    }
    for i in 0..6 {
        let pos = [(x + i * 2 - 5) as f32 + 0.5, y as f32, (z + i % 3 * 2) as f32 + 0.5];
        s.sim.life.add(Species::Woolly, pos).farm.kept = true;
    }
}

fn school(s: &mut GameState, at: Cell) {
    level(s, at, WOOD_PLANKS);
    let [x, y, z] = at;
    for (i, k) in (-7..=7i32).flat_map(|i| (-5..=5i32).map(move |k| (i, k))) {
        let rim = i.abs() == 7 || k.abs() == 5;
        for h in 0..4 {
            let window = h == 1 && (i + k) % 3 == 0 && i.abs() != k.abs() + 2;
            if rim && !(k == 5 && i == 0 && h < 2) {
                s.sim.world.set_block(x + i, y + h, z + k, if window { GLASS } else { BRICK });
            }
        }
        s.sim.world.set_block(x + i, y + 4, z + k, WOOD_PLANKS);
    }
    let north = [0.0, 0.0, -1.0];
    for i in 0..10 {
        s.sim.put([x - 5 + i, y, z - 4], SHELF, [0.0, 0.0, 1.0]);
    }
    for i in 0..6 {
        let (a, b) = (x - 4 + i % 3 * 4, z - 1 + i / 3 * 3);
        s.sim.put([a, y, b], TABLE, north);
        s.sim.put([a - 1, y, b], CHAIR, [1.0, 0.0, 0.0]);
        s.sim.put([a + 1, y, b], CHAIR, [-1.0, 0.0, 0.0]);
    }
    for (i, k) in [(-6, -3), (6, -3), (-6, 0), (6, 0), (-6, 3), (6, 3)] {
        s.sim.put([x + i, y, z + k], TORCH, north);
    }
}

/// The deepest water around the first village. Slow, asked only once.
fn deep(s: &GameState) -> Option<Cell> {
    let [x, _, z] = s.sim.world.lines.home()?;
    let spots = (0..120 * 120).map(|i| [x + (i % 120 - 60) * 24, z + (i / 120 - 60) * 24]);
    let [x, z] = spots.min_by_key(|c| s.sim.world.lines.height(c[0], c[1]))?;
    Some([x, SEA_LEVEL, z])
}

fn raft(s: &mut GameState, [x, y, z]: Cell) {
    s.sim.world.ensure_chunks_around(x, z, 4);
    for (i, k) in (-2..=2).flat_map(|i| (-3..=3).map(move |k| (i, k))) {
        s.sim.world.set_block(x + i, y, z + k, WOOD_PLANKS);
    }
    s.sim.world.set_block(x, y + 1, z - 2, HELM);
    super::fog::stand(s, [x as f32 + 0.5, y as f32 + 1.2, z as f32 + 1.0], 0.0, 0.1);
}

/// Turn to the first entry of a kind.
fn rows(s: &mut GameState, is: impl Fn(&Entry) -> bool) {
    s.diary = s.campaign.as_ref().and_then(|c| entries(&c.story).iter().position(is)).or(s.diary);
}

/// Every picture; `new` once a second.
pub(super) fn work(s: &mut GameState, second: u32, new: bool) {
    let sails = (37..50).contains(&second);
    s.player.forward = sails && s.player.seat.is_some();
    if !new {
        return;
    }
    let village = s.sim.world.lines.village(0).unwrap_or_default();
    let yard_at = [village[0] + 4, village[1] + 1, village[2] + 40];
    let school_at = [village[0] + 34, village[1] + 1, village[2] + 14];
    let middle = |c: Cell| c.map(|v| v as f32 + 0.5);
    match second {
        3 => visit(s, false),
        9 => visit(s, true),
        15 => {
            let eye = middle(yard_at);
            look(s, add(eye, [6.0, 4.0, 5.0]), add(eye, [-2.0, 0.0, -2.0]));
            yard(s, yard_at);
        }
        24 => {
            let eye = middle(school_at);
            look(s, add(eye, [0.0, 0.2, 3.0]), add(eye, [-1.0, 1.0, -4.0]));
            school(s, school_at);
        }
        33 => {
            if let Some(at) = deep(s) {
                s.sim.world.ensure_chunks_around(at[0], at[2], 4);
                raft(s, at);
            }
        }
        36 => {
            let [x, y, z] = floor3(s);
            let helm = (-4..=4).flat_map(|i| (-4..=4).flat_map(move |k| (-2..=2).map(move |h| [x + i, y + h, z + k]))).find(|c| s.sim.world.get_block(c[0], c[1], c[2]) == HELM);
            let boards = helm.is_some_and(|h| crate::session::touch(s, h));
            anyos_std::println!("forger: errands helm {:?} boards {}", helm, boards);
        }
        51 => {
            if let Some([x, _, z]) = deep(s) {
                let bottom = s.sim.world.lines.height(x, z);
                look(s, [x as f32 + 0.5, bottom as f32 + 0.3, z as f32 + 0.5], [x as f32 + 7.0, bottom as f32 + 1.0, z as f32 + 4.0]);
            }
        }
        58 => {
            let eye = middle(village);
            look(s, add(eye, [16.0, 7.0, 16.0]), eye);
            s.diary = Some(1);
        }
        62 => {
            crate::ui::diary::pin(s);
            crate::ui::diary::step(s, 2);
        }
        66 => rows(s, |e| matches!(e, Entry::Sheet(_))),
        70 => rows(s, |e| matches!(e, Entry::Person(_))),
        74 => rows(s, |e| matches!(e, Entry::Decisions)),
        78 => s.diary = None,
        _ => {}
    }
    let Some(c) = &s.campaign else { return };
    let side: alloc::vec::Vec<u8> = (90..=102).filter(|n| c.story.is_done(*n)).collect();
    let e = &c.errands;
    let open = |n: u8| c.story.open().find(|t| t.number == n).map(|t| crate::theatre::with_facts(s, |f| (0..t.needs.len()).map(|i| c.story.progress(t, i, f)).collect::<alloc::vec::Vec<_>>()));
    anyos_std::println!("forger: errands yard {:?} school {:?}", open(91), open(96));
    let sum = |n: Need| c.story.counted(n);
    anyos_std::println!("forger: errands {}s hour {} done {:?} herd {} pages {} temples {} sailed {} under {} seat {}", second, crate::clock::hour(anyos_std::sys::uptime_ms()) as i32, side, e.herd, sum(Need::Pages(12)), sum(Need::Temples(3)), sum(Need::Sail(3000)), e.under, s.player.seat.is_some());
}

fn floor3(s: &GameState) -> Cell {
    crate::session::place(s).map(floor)
}
