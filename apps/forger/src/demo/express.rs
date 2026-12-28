//! An electric train at the first station: seen from the platform, then a
//! ride along the old line with a wire over it.

use alloc::vec::Vec;

use super::{Demo, Scene};
use crate::block::*;
use crate::math::*;
use crate::physics::{overhead, rail};
use crate::state::GameState;
use crate::world::World;

/// The driver's car.
const LEAD: u32 = 900;
const HOST: u32 = crate::net::server::HOST;
/// Blocks between two masts, and generators beside the substation.
const APART: usize = 20;
const GENERATORS: i32 = 10;
/// Masts set by hand.
const BY_HAND: usize = 24;
/// The second in which the train of the story goes back to the station.
const AGAIN: u32 = 60;

/// Where masts belong along the old line up to its next stop: the cell and
/// the side of the arm.
fn feet(w: &World, stop: i32) -> Vec<([i32; 3], usize)> {
    let bed = super::lastrail::bed(w, stop);
    let mut out = Vec::new();
    let mut since = APART - 8;
    for &[x, y, z] in &bed {
        since += 1;
        let Some(shape) = rail::shape(w, [x, y, z]).filter(|s| !(2..6).contains(s)) else { continue };
        if since < APART && !overhead::bends(w, [x, y, z]) {
            continue;
        }
        // North of the rails, or west of them.
        out.push(if rail::ends(shape)[0].0 % 2 == 1 { ([x, y, z - 1], 2) } else { ([x - 1, y, z], 1) });
        since = 0;
    }
    out
}

/// The masts of the first blocks, for the work by hand.
fn first(w: &World) -> Vec<[i32; 3]> {
    feet(w, 1).into_iter().take(BY_HAND).map(|f| f.0).collect()
}

/// What the ride begins before.
#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Station,
    Curve,
    Tunnel,
    /// From the station, with the tasks of the story.
    Story,
    /// Masts, power and train are built first, from the bag.
    Built,
}

impl Part {
    fn at_home(self) -> bool {
        matches!(self, Part::Station | Part::Story | Part::Built)
    }
}

/// The two tasks of the story: a wire to the second stop, and the race.
pub fn story(s: &mut GameState) -> Demo {
    super::lastrail::first_chapter(s);
    if let Some(c) = &mut s.campaign {
        // Everything is done but these two.
        let mut told = c.story.pack();
        told[..16].fill(0xFF);
        [89usize, 127].iter().for_each(|n| told[n / 8] &= !(1 << (n % 8)));
        c.story = crate::story::Story::unpack(&told).unwrap_or_default();
        c.tale = None;
    }
    let w = &mut s.sim.world;
    for c in super::lastrail::bed(w, 1) {
        if rail::shape(w, c).is_none() {
            let shape = w.lines.planned(c).unwrap_or(0);
            w.set_block(c[0], c[1], c[2], rail_cell(shape));
        }
    }
    express(s, Part::Story)
}

/// The place on the old line some way before a curve or tunnel.
fn before(w: &World, part: Part) -> Option<[[i32; 3]; 2]> {
    let bed = super::lastrail::bed(w, 3);
    let found = bed.iter().enumerate().skip(400).position(|(_, c)| match part {
        Part::Curve => rail::shape(w, *c).is_some_and(|s| (2..6).contains(&s)),
        _ => w.lines.way(*c) == 1,
    })? + 400;
    // The train stands on a straight piece.
    let from = (30..found - 30).rev().filter(|i| found - i > 160).find(|&i| (i - 24..i + 2).all(|k| rail::shape(w, bed[k]).is_some_and(|s| !(2..6).contains(&s))))?;
    anyos_std::println!("forger: express begins at {:?}, goal at {:?}", bed[from], bed[found]);
    Some([bed[from], bed[from + 1]])
}

pub fn express(s: &mut GameState, part: Part) -> Demo {
    s.sim.rails.trains.clear();
    let Some([x, y, z]) = s.sim.world.lines.home() else { return Demo::of(Scene::steps(move |s, second| act(s, part, second))) };
    let w = &mut s.sim.world;
    let start = if part.at_home() { None } else { before(w, part) };
    let masts = if part == Part::Built { Vec::new() } else { feet(w, if start.is_some() { 3 } else { 1 }) };
    for &(foot, side) in &masts {
        overhead::mast(foot, side).for_each(|([x, y, z], id)| w.set_block(x, y, z, id));
    }
    // Generators in a row, a cable along them and the substation.
    for i in 0..=GENERATORS + 1 {
        for k in -8..=-5 {
            w.set_block(x + 30 + i, y - 1, z + k, CONCRETE);
            (0..4).for_each(|h| w.set_block(x + 30 + i, y + h, z + k, AIR));
        }
        if part == Part::Built {
            continue;
        }
        if i > 0 {
            w.set_block(x + 30 + i, y, z - 6, CABLE);
        }
        if i > 1 {
            w.set_block(x + 30 + i, y, z - 7, fueled(TANK));
        }
    }
    if part == Part::Built {
        view(s, [27.0, 1.2, 4.6], [19.0, 1.0, 0.0]);
        return Demo::of(Scene::steps(move |s, second| act(s, part, second)));
    }
    w.set_block(x + 30, y, z - 6, SUBSTATION);
    let kinds = [EXPRESS, SALOON, SALOON, SALOON, EXPRESS];
    for (i, kind) in kinds.into_iter().enumerate() {
        let ([x, y, z], [dx, dz]) = match start {
            Some([a, b]) => (a, [b[0] - a[0], b[2] - a[2]]),
            None => ([x + 22, y, z], [1, 0]),
        };
        let look = [dx, 0, dz].map(|v| if i == 4 { -v as f32 } else { v as f32 });
        for back in 0..3 {
            let far = i as i32 * 4 - back;
            let at = [x - dx * far, y, z - dz * far];
            // The line may rise along the train.
            let Some(at) = [0, -1, 1, -2, 2].iter().map(|h| [at[0], at[1] + h, at[2]]).find(|c| rail::shape(&s.sim.world, *c).is_some()) else { continue };
            let trains = s.sim.rails.trains.clone();
            let there = s.sim.rails.place(&s.sim.world, LEAD + i as u32, kind, at, look);
            if there.is_ok() && s.sim.rails.trains.len() == 1 {
                break;
            }
            s.sim.rails.trains = trains;
        }
    }
    anyos_std::println!("forger: express {} masts, {} cars", masts.len(), s.sim.rails.trains.iter().map(|t| t.cars.len()).sum::<usize>());
    match start {
        Some([a, _]) => super::errands::look(s, [a[0] as f32 + 4.0, a[1] as f32 + 4.0, a[2] as f32 + 6.0], a.map(|v| v as f32)),
        None => view(s, [27.0, 1.2, 4.6], [19.0, 1.0, 0.0]),
    }
    Demo::of(Scene::steps(move |s, second| act(s, part, second)))
}

fn view(s: &mut GameState, from: V3, to: V3) {
    let Some(home) = s.sim.world.lines.home() else { return };
    let at = |p: V3| add(home.map(|v| v as f32 + 0.5), p);
    super::errands::look(s, at(from), at(to));
}

pub fn act(s: &mut GameState, part: Part, second: u32) {
    if part == Part::Built && second < super::rigging::TAKES {
        let Some(home) = s.sim.world.lines.home() else { return };
        let feet = first(&s.sim.world);
        return super::rigging::act(s, &feet, home, GENERATORS, second);
    }
    let second = if part == Part::Built { second - super::rigging::TAKES } else { second };
    let lead = s.sim.rails.trains.first().and_then(|t| t.cars.first()).map_or(LEAD, |c| c.id);
    // The first task is over soon. For the race the train starts again.
    let second = if part == Part::Story && second >= AGAIN {
        if second == AGAIN {
            s.sim.leave(HOST);
            s.player.seat = None;
            express(s, part);
        }
        second - AGAIN
    } else {
        second
    };
    // Without the walk around the station the ride begins at once.
    let walk = matches!(part, Part::Station | Part::Built);
    let second = if walk { second } else { second + 20 };
    match second {
        8 if walk => view(s, [31.5, 0.6, 3.6], [22.0, 1.4, 0.0]),
        16 if walk => view(s, [24.0, 2.0, -11.0], [31.0, 1.2, -4.0]),
        24 => {
            s.player.set_flying(false);
            s.sim.rails.handle(HOST, lead, AIR, 0);
            s.outside = true;
        }
        34 | 48 => s.outside = false,
        44 | 60 => s.outside = true,
        _ => {}
    }
    s.player.forward = second > 25;
    if let Some(e) = s.sim.rails.seen.iter().find(|e| e.id == lead) {
        if let Some(c) = s.campaign.as_ref().filter(|_| part == Part::Story) {
            anyos_std::println!("forger: story swift={} dash={:?} won={} done={:?}", c.express.speed, c.express.ride.time, c.express.won, [89, 127].map(|n| c.story.is_done(n)));
        }
        let takes: f32 = s.sim.world.traction.values().sum();
        anyos_std::println!("forger: express {}s at {:?} speed={} power={} takes={} wire={}", second, e.pos.map(floor), e.speed, e.steam, takes, e.burns);
    }
}
