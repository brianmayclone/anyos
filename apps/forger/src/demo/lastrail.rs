//! What the campaign begins with: rails that end behind the platform, a
//! broken viaduct and a buried tunnel.

use core::sync::atomic::{AtomicI32, Ordering};

use super::{Demo, Scene, Stop};
use crate::state::GameState;

pub fn last_rail(s: &mut GameState) -> Demo {
    let lines = &s.sim.world.lines;
    let mut stops = alloc::vec::Vec::new();
    let mut see = |[x, y, z]: [i32; 3], from: [f32; 3], to: [f32; 3]| {
        let at = |p: [f32; 3]| [x as f32 + p[0], y as f32 + p[1], z as f32 + p[2]];
        stops.push(Stop { from: at(from), to: at(to) });
    };
    if let Some(home) = lines.home() {
        see(home, [6.0, 4.0, 7.0], [30.0, 0.0, 0.0]);
        see(home, [34.0, 2.0, 1.5], [4.0, 1.0, 0.0]);
    }
    if let Some((gap, [before, fall])) = lines.wounds() {
        see(gap, [-14.0, 9.0, 24.0], [2.0, -5.0, 0.0]);
        see(gap, [-20.0, 1.2, 0.0], [10.0, -1.0, 0.0]);
        let to = [0, 1, 2].map(|i| (fall[i] - before[i]) as f32);
        see(before, [0.5, 0.4, 0.5], [to[0] + 0.5, to[1] + 1.0, to[2] + 0.5]);
    }
    s.player.set_flying(true);
    Demo::of(Scene::Tour(stops))
}

/// The first chapter: the letter, everybody of the story is spoken to, gets
/// what they wait for, and the first question is answered.
pub fn first_chapter(s: &mut GameState) -> Demo {
    if let Some(world) = crate::theatre::create("The last rail", 42) {
        crate::menu::open_world(s, &world.id);
    }
    Demo::of(Scene::steps(tell))
}

/// Let the tester open the map without the tour answering on their behalf.
#[cfg(feature = "scenes")]
pub fn map_check(s: &mut GameState, complete: bool) -> Demo {
    use crate::campaign::{Speaker, Tale};
    use crate::story::{Story, Who::Mara};

    let mut demo = first_chapter(s);
    demo.scene = Scene::Look;
    let from = crate::session::place(s);
    if let Some(c) = &mut s.campaign {
        let mut told = c.story.pack();
        if complete {
            told[..16].fill(0xff);
        } else {
            // The first four tasks are done. Mara has the coal, but no answer.
            told[0] = 0b1111;
        }
        c.story = Story::unpack(&told).unwrap_or_default();
        c.tale = None;
        if !complete {
            let _ = c.story.hand(Mara, |_| 120);
            let task = c.story.business(Mara, |_| 0);
            c.tale = Some(Tale { who: Speaker::Cast(Mara), task, since: crate::outside::uptime(), from });
        }
    }
    demo
}

/// The second chapter, after the coal went to the village, or only its last
/// task.
pub fn second_chapter(s: &mut GameState, last: bool) -> Demo {
    let demo = first_chapter(s);
    if let Some(c) = &mut s.campaign {
        let mut told = c.story.pack();
        told[0] = 0b11_1111;
        told[16] = 1;
        if last {
            // Everything up to the ride, with rails from the villages.
            (told[0], told[1], told[2]) = (0xFF, 0b0111_0011, 0b100);
            told[17] = 1;
        }
        c.story = crate::story::Story::unpack(&told).unwrap_or_default();
        c.tale = None;
    }
    demo
}

/// The old line from the first station to a stop, cell by cell.
pub(super) fn bed(world: &crate::world::World, stop: i32) -> alloc::vec::Vec<[i32; 3]> {
    use crate::physics::rail::{ends, AHEAD};
    let mut out = alloc::vec::Vec::new();
    let Some(mut c) = world.lines.home() else { return out };
    let mut from = 3;
    for _ in 0..40_000 {
        let Some((d, high)) = world.lines.planned(c).and_then(|s| ends(s).into_iter().find(|e| e.0 != from)) else { break };
        out.push(c);
        if world.lines.at_platform(c) == Some(stop) {
            break;
        }
        let next = [c[0] + AHEAD[d][0], c[1] + high as i32, c[2] + AHEAD[d][2]];
        c = if world.lines.planned(next).is_some() { next } else { [next[0], next[1] - 1, next[2]] };
        from = (d + 2) % 4;
    }
    out
}

/// The last stop rails were laid to.
static LAID: AtomicI32 = AtomicI32::new(0);

/// What a task wants that is done on the way, not at home.
fn travel(s: &mut GameState, need: &crate::story::tasks::Need) {
    use crate::block;
    use crate::story::tasks::Need;
    match *need {
        Need::Reach(stop) if s.player.seat.is_none() => {
            if let Some([x, y, z]) = bed(&s.sim.world, stop).last() {
                s.player.move_to(*x as f32 + 0.5, *y as f32 + 1.0, *z as f32 + 2.5);
            }
        }
        // Once: the whole way takes a second to follow.
        Need::Join(stop) if LAID.swap(stop, Ordering::Relaxed) != stop => {
            for c in bed(&s.sim.world, stop) {
                if crate::physics::rail::shape(&s.sim.world, c).is_none() {
                    let shape = s.sim.world.lines.planned(c).unwrap_or(0);
                    s.sim.world.set_block(c[0], c[1], c[2], block::rail_cell(shape));
                }
            }
        }
        Need::Ride if s.player.seat.is_none() => {
            // One stop at a time, the picture goes on in between.
            let laid = LAID.load(Ordering::Relaxed);
            if laid < 3 {
                return travel(s, &Need::Join(laid + 1));
            }
            // An engine of its own close to the last stop.
            let cells = bed(&s.sim.world, 3);
            let Some(&at) = cells.get(cells.len().saturating_sub(12)) else { return };
            let middle = crate::sim::middle(at);
            s.player.move_to(middle[0], middle[1] + 1.0, middle[2] + 2.0);
            if s.sim.put(at, block::LOCO, crate::math::sub(middle, [1.0, 0.0, 0.0])) {
                s.sim.rails.step(&mut s.sim.world, |_| true, 0.0);
            }
            let near = |c: &&crate::physics::train::Seen| c.kind == block::LOCO && crate::math::length(crate::math::sub(c.pos, middle)) < 8.0;
            if let Some(id) = s.sim.rails.seen.iter().find(near).map(|c| c.id) {
                let host = crate::net::server::HOST;
                s.sim.rails.handle(host, id, block::COAL_ORE, 32);
                s.sim.rails.handle(host, id, block::AIR, 0);
                s.player.forward = true;
            }
        }
        _ => {}
    }
}

/// The track wagon before the engine lays rails from the station on.
pub fn wagon(s: &mut GameState) -> Demo {
    use crate::block;
    let mut demo = first_chapter(s);
    demo.scene = Scene::each(build);
    let Some(c) = &mut s.campaign else { return demo };
    c.tale = None;
    if let Some([x, y, z]) = s.sim.world.lines.home() {
        s.sim.world.ensure_chunks_around(x, z, 6);
        for off in 8..16 {
            let at = [x + off, y, z];
            if s.sim.put(at, block::LAYER, crate::math::sub(crate::sim::middle(at), [1.0, 0.0, 0.0])) {
                break;
            }
        }
        s.player.move_to(x as f32 + 14.0, y as f32 + 1.0, z as f32 + 4.0);
    }
    demo
}

pub(super) fn build(s: &mut GameState, second: u32, new: bool) {
    use crate::block;
    let host = crate::net::server::HOST;
    let find = |s: &GameState, kind| s.sim.rails.seen.iter().find(|c| c.kind == kind).cloned();
    let (Some(engine), Some(layer)) = (find(s, block::LOCO), find(s, block::LAYER)) else { return };
    if new && second % 3 == 0 {
        let [x, y, z] = layer.pos.map(|v| v as i32);
        anyos_std::println!("forger: wagon {}s at {} {} {} speed {} rails {} steam {} trains {}", second, x, y, z, (engine.speed * 10.0) as i32, layer.load.1, (engine.steam * 100.0) as i32, s.sim.rails.trains.len());
    }
    if (5..12).contains(&second) {
        // First from close by.
        let side = if second < 8 { [-3.2, 2.6] } else { [0.4, 3.4] };
        let nose = if engine.pos[0] > layer.pos[0] { -1.0 } else { 1.0 };
        let (x, z) = (layer.pos[0] - side[0] * nose, layer.pos[2] + side[1]);
        s.player.set_flying(true);
        s.player.move_to(x, layer.pos[1] + 0.3, z);
        s.player.yaw = crate::math::atan2(layer.pos[0] - x, z - layer.pos[2]);
        s.player.pitch = 0.1;
    }
    if second > 12 {
        s.outside = second < 36;
        s.player.yaw = engine.yaw() + if second < 24 { 2.8 } else if second < 36 { 0.7 } else { 0.0 };
        s.player.pitch = if second < 36 { 0.24 } else { 0.1 };
    }
    if !new {
        return;
    }
    match second {
        4 => {
            (0..4).for_each(|_| {
                s.sim.rails.handle(host, engine.id, block::COAL_ORE, 32);
            });
            (0..8).for_each(|_| {
                s.sim.rails.handle(host, layer.id, block::RAIL, 128);
            });
            if let Some(car) = s.sim.rails.trains.iter_mut().flat_map(|t| &mut t.cars).find(|c| c.kind == block::LOCO) {
                (car.water, car.steam) = (1.0, 0.8);
            }
        }
        11 => {
            s.sim.rails.handle(host, engine.id, block::AIR, 0);
            s.player.forward = true;
        }
        _ => {}
    }
}

/// One step every few seconds. Goods come from nowhere here, the people do not.
pub(super) fn tell(s: &mut GameState, second: u32) {
    use crate::story::tasks::Need;
    use crate::story::Who;
    let Some(c) = &s.campaign else { return };
    if second < 8 {
        return;
    }
    if crate::theatre::asks(s).is_some() {
        if second % 8 == 7 {
            crate::theatre::choose(s, 0);
        }
        return;
    }
    let Some(task) = c.story.open().next() else { return };
    let (number, needs, name) = (task.number, task.needs, task.name);
    let told = c.tale.as_ref().is_some_and(|t| t.task.is_some_and(|t| t.number == number));
    let away = needs.iter().any(|n| matches!(n, Need::Reach(_) | Need::Join(_) | Need::Ride));
    if away && (told || s.player.seat.is_some()) {
        return needs.iter().for_each(|n| travel(s, n));
    }
    if s.player.seat.is_some() {
        s.sim.leave(crate::net::server::HOST);
        s.player.forward = false;
        return;
    }
    let who = Who::ALL.into_iter().find(|w| c.story.business(*w, |_| 0).is_some_and(|t| t.number == number));
    if super::worth::work(s, second, number, needs, told) {
        return;
    }
    for (row, n) in needs.iter().enumerate() {
        match *n {
            Need::Bring(_, id, n) | Need::Carry(id, n) => while s.inventory.count(id) < n { s.inventory.add_block(id); },
            Need::Stand(id, n) => {
                let (x, y, z) = s.player.position();
                for i in 0..n as i32 {
                    s.sim.world.set_block(x as i32 + i - 1, y as i32, z as i32 - 3 - row as i32, id);
                }
            }
            Need::Depth(n) => {
                // A shaft, as deep as asked.
                let (x, _, z) = s.player.position();
                let (x, z) = (x as i32 + 6, z as i32);
                let top = s.sim.world.height(x, z);
                (top - n as i32 - 3..=top + 1).for_each(|y| s.sim.world.set_block(x, y, z, crate::block::AIR));
                s.player.move_to(x as f32 + 0.5, (top - n as i32 - 2) as f32, z as f32 + 0.5);
            }
            _ => {}
        }
    }
    let Some(who) = who else { return };
    let at = s.sim.world.lines.home().unwrap_or_default();
    let found = s.sim.life.creatures.iter().find(|c| c.species == crate::life::Species::Villager && crate::life::village::NAMES.get(c.master as u8 as usize) == Some(&who.name())).map(|c| (c.id, c.pos));
    let Some((id, p)) = found else {
        // They come out once somebody is in the village.
        s.player.move_to(at[0] as f32, at[1] as f32 + 1.0, at[2] as f32 - 28.0);
        anyos_std::println!("forger: {} is not here yet", who.name());
        return;
    };
    s.player.move_to(p[0], p[1] + 0.1, p[2] + 2.4);
    s.player.yaw = 0.0;
    s.player.pitch = 0.0;
    if second % 3 == 0 && crate::theatre::speak(s, id) {
        anyos_std::println!("forger: spoke to {} about {}", who.name(), name);
    }
}
