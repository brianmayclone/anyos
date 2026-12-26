//! The line to the north before it is built: where the stakes of both ways
//! belong, which of them stand, and how far the rails follow a way.

use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};

use crate::block;
use crate::land::route::{self, MARKS};
use crate::land::{Lines, Stop};
use crate::physics::rail::Inspector;
use crate::physics::Cell;
use crate::session::{place, say};
use crate::state::GameState;
use crate::story::choices::{CHOICES, NORTH};
use crate::story::tasks::Need;
use crate::world::World;

/// So near to its mark a stake counts.
const REACH: i32 = 12;
/// Rails have passed a mark this close to them.
const BESIDE: i32 = 160;
/// Rails that are followed at a time.
const STEPS: usize = 400;
/// The end of the first station that the line to the north starts from.
const WEST: usize = 3;

pub struct Route {
    pub corners: Vec<[i32; 2]>,
    pub marks: Vec<[i32; 2]>,
}

#[derive(Default)]
pub struct Survey {
    /// Both ways, once somebody asks for them.
    pub routes: Vec<Route>,
    /// Marks with a stake close to the player, a bit for each.
    pub staked: [u16; 2],
    /// Marks the rails have passed, and the station in the north.
    pub line: u16,
    inspector: Inspector,
}

/// Bits of what a rail has come to: the marks of a way, and after them the
/// station in the north.
pub fn passed(route: &Route, north: &Stop, [x, _, z]: Cell) -> u32 {
    let near = |[a, b]: [i32; 2], far: i32| (a - x).abs() <= far && (b - z).abs() <= far;
    let marks = route.marks.iter().enumerate().filter(|(_, m)| near(**m, BESIDE)).fold(0, |bits, (i, _)| bits | 1 << i);
    let there = (north.pos[0] - x).abs() <= 8 && (north.pos[2] - z).abs() <= 48;
    marks | (there as u32) << MARKS
}

pub fn routes(lines: &Lines) -> Vec<Route> {
    [route::STRAIGHT, route::COAST].into_iter().filter_map(|w| Some(Route { corners: route::way(lines, w)?, marks: route::marks(lines, w) })).collect()
}

/// Whether a stake stands at a mark.
fn stands(world: &World, [mx, mz]: [i32; 2]) -> bool {
    let columns = (-REACH..=REACH).flat_map(|x| (-REACH..=REACH).map(move |z| (mx + x, mz + z)));
    columns.into_iter().any(|(x, z)| {
        let top = world.height(x, z);
        (top - 1..=top + 2).any(|y| world.get_block(x, y, z) == block::STAKE)
    })
}

/// What of the two ways is on the map now: which way, and the marks that
/// still want a stake.
pub fn shown(s: &GameState) -> Vec<(&Route, u16)> {
    let Some(c) = &s.campaign else { return Vec::new() };
    let of = |way: u8, left: u16| c.survey.routes.get(way as usize).map(|r| (r, left));
    let all = (1 << MARKS) - 1;
    c.story.open().flat_map(|t| t.needs).flat_map(|n| match *n {
        Need::Survey(way) => alloc::vec![of(way, all & !c.story.surveyed(way))],
        Need::Decide(NORTH) => alloc::vec![of(0, 0), of(1, 0)],
        Need::Line(way) => alloc::vec![of(way, all & !c.survey.line)],
        _ => Vec::new(),
    }).flatten().collect()
}

pub fn tick(s: &mut GameState) {
    let at = place(s);
    let Some(c) = &mut s.campaign else { return };
    let world = &s.sim.world;
    let (mut stakes, mut line, mut ask) = (Vec::new(), None, false);
    for n in c.story.open().flat_map(|t| t.needs) {
        match *n {
            Need::Survey(way) => stakes.push(way),
            Need::Line(way) => line = Some(way),
            Need::Decide(NORTH) => ask = true,
            _ => {}
        }
    }
    if stakes.is_empty() && line.is_none() && !ask {
        return;
    }
    if c.survey.routes.is_empty() {
        c.survey.routes = routes(&world.lines);
    }
    if let Some((route, north)) = line.and_then(|w| c.survey.routes.get(w as usize)).zip(world.lines.north()) {
        if let Some(bits) = c.survey.inspector.follow(world, WEST, STEPS, |c| passed(route, &north, c)) {
            c.survey.line = bits as u16;
        }
    }
    let mut news = Vec::new();
    for way in stakes {
        let Some(route) = c.survey.routes.get(way as usize) else { continue };
        let near = |m: &[i32; 2]| (m[0] as f32 - at[0]).abs() < 48.0 && (m[1] as f32 - at[2]).abs() < 48.0;
        let bits = route.marks.iter().enumerate().filter(|(_, m)| near(m) && stands(world, **m)).fold(0u16, |b, (i, _)| b | 1 << i);
        let before = c.story.surveyed(way);
        c.survey.staked[way as usize] = bits;
        if bits & !before != 0 {
            news.push(((before | bits).count_ones(), CHOICES[NORTH as usize].ways[way as usize].name));
        }
    }
    for (n, name) in news {
        say(s, "", &tf("{}: stake {} of {} stands.", &[&t(name), &n, &(MARKS as u32)]));
    }
}
