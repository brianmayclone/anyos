//! The wolves of the north: along their prints to the den, then one of the
//! three ways with them.

use super::errands::look;
use super::{northway, Demo, Scene};
use crate::block::*;
use crate::life::errand::Errand;
use crate::life::trail::TRAIL;
use crate::life::Species;
use crate::math::*;
use crate::state::GameState;
use crate::story::choices::WOLVES;
use crate::story::tasks::Need;

/// The way to the den takes so many seconds, then the answer is given.
const LEG: u32 = 5;
const DECIDED: u32 = 6 + TRAIL as u32 * LEG;
/// Metres a second somebody walks with meat in the hand.
const PACE: f32 = 3.4;

pub fn wolves(s: &mut GameState, way: u8) -> Demo {
    let mut demo = northway::fifth_chapter(s);
    demo.scene = Scene::each(move |s, second, new| work(s, way, second, new));
    if let Some(c) = &mut s.campaign {
        let mut told = c.story.pack();
        for n in [43, 44, 45, 46, 48] {
            told[n / 8] |= 1 << (n % 8);
        }
        told[20] = 1;
        c.story = crate::story::Story::unpack(&told).unwrap_or_default();
    }
    for id in [TORCH, BOW] {
        s.inventory.add_block(id);
    }
    (0..12).for_each(|_| _ = s.inventory.add_block(MEAT));
    s.vitals.survival = false;
    demo
}

fn stand_at(s: &mut GameState, [x, z]: [f32; 2], to: V3) {
    s.sim.world.ensure_chunks_around(floor(x), floor(z), 4);
    let y = crate::life::ground(&s.sim.world, floor(x), floor(z)).unwrap_or(s.sim.world.height(floor(x), floor(z)) + 1);
    look(s, [x, y as f32 + 0.1, z], to);
}

fn on_land(s: &GameState, [x, z]: [i32; 2]) -> V3 {
    [x as f32 + 0.5, s.sim.world.height(x, z) as f32 + 1.0, z as f32 + 0.5]
}

pub(super) fn work(s: &mut GameState, way: u8, second: u32, new: bool) {
    let Some(well) = s.sim.world.lines.north().and_then(|n| n.village).map(|v| v.pos) else { return };
    let Some(c) = &s.campaign else { return };
    let found = if c.story.is_done(109) { TRAIL } else { c.story.counted(Need::Trail(5)) as usize };
    let undecided = c.story.way(WOLVES).is_none();
    let places = c.wolves.way.clone();
    let pack: alloc::vec::Vec<(u32, V3)> = s.sim.life.creatures.iter().filter(|m| m.mind.errand == Some(Errand::Pack) && !m.is_down()).map(|m| (m.id, m.pos)).collect();
    if new {
        let sheep = s.sim.life.creatures.iter().filter(|m| matches!(m.mind.errand, Some(Errand::Flock(_))) && !m.is_down()).count();
        let counts = [Need::Trail(5), Need::Cull(5), Need::Raids(3), Need::Lead(4)].map(|n| c.story.counted(n));
        let me = crate::session::place(s);
        let near = pack.iter().map(|p| length(sub(p.1, me)) as i32).collect::<alloc::vec::Vec<_>>();
        let done: alloc::vec::Vec<u8> = (109..=113).filter(|n| c.story.is_done(*n)).collect();
        anyos_std::println!("forger: wolves {}s counts {:?} pack {:?} sheep {} done {:?} way {:?}", second, counts, near, sheep, done, c.story.way(WOLVES));
    }
    if new && second == 2 {
        stand_at(s, [well[0] as f32 + 6.0, well[2] as f32 + 6.0], crate::sim::middle(well));
    }
    if places.len() < TRAIL {
        return;
    }
    if new && second >= 6 && found < TRAIL {
        // Loading land may take longer than a second: the count leads.
        let (k, part) = (found, (second - 6) % LEG);
        let from = if k == 0 { [well[0], well[2]] } else { places[k - 1] };
        let to = places[k];
        // Halfway along the prints, then at the place itself.
        let share = if part < LEG - 2 { 0.45 + part as f32 * 0.03 } else { 1.0 };
        let at = [0, 1].map(|i| from[i] as f32 + 0.5 + (to[i] - from[i]) as f32 * share);
        let end = on_land(s, to);
        stand_at(s, at, end);
        s.player.pitch = 0.42;
        return;
    }
    if new && second >= DECIDED && undecided {
        if let Some(c) = &mut s.campaign {
            anyos_std::println!("forger: wolves decided {}", c.story.decide(WOLVES, way));
        }
    }
    if second <= DECIDED || undecided {
        return;
    }
    match way {
        0 => hunt(s, places[TRAIL - 1], &pack, second, new),
        1 => guard(s, &pack, second, new),
        _ => lead(s, &places, second, new),
    }
}

/// From a distance, one blow after the other like from a bow.
fn hunt(s: &mut GameState, den: [i32; 2], pack: &[(u32, V3)], second: u32, new: bool) {
    if !new {
        return;
    }
    let at = on_land(s, den);
    let me = crate::session::place(s);
    match pack.first() {
        Some((id, pos)) if second > DECIDED + 8 && second % 3 == 0 => {
            let _ = s.sim.hit(*id, 40.0, me);
            look(s, me, *pos);
        }
        Some(_) => {}
        None => stand_at(s, [at[0] + 17.0, at[2] + 9.0], at),
    }
}

/// With a torch in the middle of the sheep; the second raid is left alone.
fn guard(s: &mut GameState, pack: &[(u32, V3)], second: u32, new: bool) {
    let Some(c) = &s.campaign else { return };
    let Some(yard) = c.wolves.pasture else {
        if new {
            let [x, y, z] = s.sim.world.lines.north().and_then(|n| n.village).map_or([0; 3], |v| v.pos);
            stand_at(s, [x as f32 + 10.0, z as f32], crate::sim::middle([x + 20, y, z]));
        }
        return;
    };
    let middle = crate::sim::middle(yard);
    let away = second < DECIDED + 75;
    s.inventory.bind(if away { BOW } else { TORCH });
    let me = crate::session::place(s);
    if !away && length(sub(middle, me)) > 9.0 || away && new && second == DECIDED + 5 {
        let off = if away { 30.0 } else { 1.5 };
        stand_at(s, [middle[0] + off, middle[2]], middle);
    }
    // Towards the closest one.
    let close = pack.iter().min_by(|a, b| length(sub(a.1, me)).total_cmp(&length(sub(b.1, me))));
    if let Some((_, pos)) = close.filter(|_| new) {
        look(s, me, add(*pos, [0.0, 0.5, 0.0]));
    }
}

/// Ahead of them with meat in the hand, and a piece for them at each place.
fn lead(s: &mut GameState, places: &[[i32; 2]], second: u32, new: bool) {
    let stage = s.campaign.as_ref().map_or(0, |c| c.story.counted(Need::Lead(4)) as usize);
    let (Some(from), Some(to)) = (places.get(TRAIL - 1 + stage), places.get(TRAIL + stage)) else { return };
    s.inventory.bind(MEAT);
    let me = crate::session::place(s);
    let goal = on_land(s, *to);
    let left = [goal[0] - me[0], 0.0, goal[2] - me[2]];
    if second < DECIDED + 12 {
        if new && second == DECIDED + 2 {
            let at = on_land(s, *from);
            stand_at(s, [at[0] + 20.0, at[2] + 4.0], at);
        }
        return;
    }
    if !new {
        return;
    }
    if length(left) > 5.0 {
        let step = scale(normalize(left), PACE);
        let close = s.sim.life.creatures.iter().filter(|m| m.species == Species::Wolf).map(|m| (m.pos, length(sub(m.pos, me)))).min_by(|a, b| a.1.total_cmp(&b.1));
        // They have to keep up. Now and then a look back at them.
        let waits = close.is_none_or(|c| c.1 > 34.0);
        let at = if waits { [me[0], me[2]] } else { [me[0] + step[0], me[2] + step[2]] };
        let back = close.filter(|_| second % 8 < 4).map_or(goal, |c| add(c.0, [0.0, 0.4, 0.0]));
        stand_at(s, at, back);
    } else if second % 6 == 0 {
        s.player.pitch = 0.3;
        crate::session::toss(s);
    } else if second % 6 == 1 {
        // Leave them to it.
        stand_at(s, [me[0] + 8.0, me[2]], goal);
    }
}
