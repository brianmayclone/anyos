//! The seventh chapter in the world: the lower houses at the water, whether
//! their dams would hold, and the night in which the river comes.

use super::Campaign;
use super::stage::{line, place, tell, Cue, Line, Stage, Tone};
use alloc::vec::Vec;

use super::{course::near_stop, night};
use crate::land::Lines;
use crate::block;
use crate::land::shore::{self, Yard, DEEP, LONG};
use crate::life::homes;
use crate::math::*;
use crate::story::choices::{DAM, POWER};
use crate::story::tasks::Need;
use crate::weather::{Kind, APPROACH};
use crate::world::{dam, World};

/// Seconds until the water comes, until it stands highest, and until it goes.
pub const CALM: f32 = 480.0;
pub const HIGHEST: f32 = 75.0;
pub const LASTS: f32 = 200.0;
const WARNINGS: [f32; 3] = [300.0, 120.0, 30.0];
/// Looks at the tasks between two looks at a dam.
const REST: u8 = 6;
/// Blocks from a yard within which it is looked at.
const NEAR: f32 = 80.0;
/// Columns around a yard the water may come through.
const AROUND: i32 = 14;
/// The leg of the line whose bridge the river takes.
const BRIDGE: i32 = 2;
/// Water wheels the river tears away.
const WHEELS: usize = 2;
/// Houses around a yard count for it.
const VILLAGE: i32 = 44;

#[derive(Default)]
pub struct Flood {
    pub yards: Vec<Yard>,
    /// Yards that stay dry, a bit for each.
    pub dry: u16,
    /// Where the water would come through, beside the player.
    pub weak: Option<[i32; 2]>,
    /// Homes around the first yard.
    pub lower: u16,
    pub over: bool,
    /// Seconds since the water was announced.
    pub since: f32,
    wait: u8,
}

/// Whether water still finds a way to the huts, and where.
fn way(world: &World, yard: &Yard) -> Option<Vec<[i32; 2]>> {
    let get = |c: [i32; 3]| world.get_block(c[0], c[1], c[2]);
    let (a, b) = (yard.at(-AROUND, -AROUND, 0), yard.at(LONG + AROUND, DEEP + AROUND, 0));
    let from = [a[0].min(b[0]), a[2].min(b[2])];
    let wide = [(a[0] - b[0]).abs() + 1, (a[2] - b[2]).abs() + 1];
    let goals: Vec<[i32; 2]> = yard.huts().iter().flat_map(|h| h.ring().collect::<Vec<_>>()).collect();
    dam::weakest(&get, from, wide, &goals)
}

fn loaded(world: &World, yard: &Yard) -> bool {
    [(-AROUND, -AROUND), (LONG + AROUND, -AROUND), (-AROUND, DEEP + AROUND), (LONG + AROUND, DEEP + AROUND)].iter().all(|&(a, b)| {
        let c = yard.at(a, b, 0);
        world.is_loaded(c[0], c[2])
    })
}

/// The water breaks through where a dam is weakest.
fn burst(world: &mut World, way: &[[i32; 2]]) {
    for &[x, z] in way {
        for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            for y in crate::world::SEA_LEVEL + 1..=crate::world::SEA_LEVEL + 2 {
                if block::is_solid(world.get_block(x + dx, y, z + dz)) {
                    world.set_block(x + dx, y, z + dz, block::AIR);
                }
            }
        }
    }
}

/// What the water leaves of the huts: no door, no bed, no light, and a hole
/// where it went through.
fn ruin(world: &mut World, yard: &Yard) {
    let mut gone = Vec::new();
    for hut in yard.huts() {
        gone.extend(hut.inside().map(|c| (c.0, block::AIR)));
        gone.extend((-1..=1).flat_map(|a| (1..=2).map(move |y| (a, y))).map(|(a, y)| (hut.at(a, -2, y), block::AIR)));
        gone.extend([(hut.at(-2, 0, 1), block::AIR), (hut.at(-2, 0, 2), block::AIR), (hut.at(-1, 0, 1), block::GRAVEL), (hut.at(1, 1, 1), block::GRAVEL)]);
    }
    world.sweep(&gone);
}

/// Where players are looked for.
pub fn places(c: &Campaign, _: &Lines) -> Vec<[i32; 2]> {
    c.flood.yards.iter().map(|y| y.middle()).map(|p| [p[0], p[2]]).collect()
}

pub fn tick(s: &mut Stage, dt: f32) {
    let at = place(s);
    let Some(c) = &mut s.campaign else { return };
    let wants = |n: fn(&Need) -> bool| c.story.open().any(|t| t.needs.iter().any(n));
    let (dams, flood, lower) = (wants(|n| *n == Need::Dams), wants(|n| *n == Need::Flood), wants(|n| matches!(n, Need::Lower(_))));
    let asked = c.story.question().is_some_and(|q| q.0 == DAM);
    if !(dams || flood || lower || asked) {
        return;
    }
    let world = &mut s.sim.world;
    if c.flood.yards.is_empty() {
        c.flood.yards = shore::yards(&world.lines);
        for yard in &c.flood.yards {
            let p = yard.huts()[0].at(0, 0, 0);
            if !world.modifications.contains_key(&(p[0], p[1], p[2])) {
                world.lay(&yard.cells());
            }
            crate::outside::note(format_args!("forger: lower houses at {:?} towards {:?}", yard.middle(), yard.out()));
        }
    }
    let news = if flood { night(s, dt) } else { None };
    if let Some(news) = news {
        tell(s, news);
    }
    let Some(c) = &mut s.campaign else { return };
    c.flood.wait = c.flood.wait.wrapping_add(1);
    if c.flood.wait % REST != 0 {
        return;
    }
    let beds = s.beds();
    let Some(c) = &mut *s.campaign else { return };
    let world = &s.sim.world;
    let close = |y: &Yard| length(sub(y.middle().map(|v| v as f32), at)) < NEAR && loaded(world, y);
    let mut news = None;
    c.flood.weak = None;
    if let Some((i, yard)) = c.flood.yards.iter().enumerate().find(|(_, y)| close(y)) {
        let found = way(world, yard);
        let new = dams && found.is_none() && c.story.counted(Need::Dams) >> i & 1 == 0;
        c.flood.dry = if found.is_none() { 1 << i } else { 0 };
        if new {
            news = Some("This dam will hold. The lower houses are safe.");
        }
        let get = |c: [i32; 3]| world.get_block(c[0], c[1], c[2]);
        c.flood.weak = found.and_then(|w| dam::gap(&get, &w)).filter(|_| dams || flood);
        if lower && i == 0 {
            c.flood.lower = homes::around(world, yard.middle(), VILLAGE, &beds).0.len() as u16;
        }
    }
    if let Some(news) = news {
        tell(s, line(news));
    }
}

/// The water is told of, it comes, it takes something, and it goes.
fn night(s: &mut Stage, dt: f32) -> Option<Line> {
    let c = s.campaign.as_mut()?;
    let before = c.flood.since;
    let now = before + dt;
    c.flood.since = now;
    let held = c.story.way(DAM);
    let passes = |at: f32| before <= at && now > at;
    let weather = &mut s.sim.weather;
    if passes(0.0) {
        weather.brew(Kind::Rain, CALM + 60.0);
    }
    if passes(CALM - APPROACH) {
        weather.brew(Kind::Storm, APPROACH + LASTS + 30.0);
    }
    if passes(CALM) {
        weather.crest = true;
        return Some(line("The river is over its banks. Now the dams have to hold."));
    }
    if passes(CALM + HIGHEST) {
        return takes(s, held);
    }
    if passes(CALM + LASTS) {
        c.flood.over = true;
        weather.crest = false;
        weather.brew(Kind::Cloudy, 180.0);
        return Some(line("The water is falling. The night is over."));
    }
    if passes(0.0) || WARNINGS.iter().any(|w| passes(CALM - w)) {
        let left = if passes(0.0) { CALM } else { CALM - now };
        return Some(if left < 60.0 { line("The water comes any moment.") } else { line("High water in {} minutes.").number((left / 60.0 + 0.5) as u32) });
    }
    None
}

/// At its highest the river takes what nobody holds.
fn takes(s: &mut Stage, held: Option<u8>) -> Option<Line> {
    let world = &mut s.sim.world;
    let washed = world.lines.washed(BRIDGE);
    let near = washed.first().copied();
    world.sweep(&washed.iter().map(|c| (*c, block::AIR)).collect::<Vec<_>>());
    let c = s.campaign.as_mut()?;
    let way_of_power = c.story.way(POWER);
    // Rails that led across it do not count any more.
    (c.joined, c.inspector) = (0, Default::default());
    let yards = c.flood.yards.clone();
    for (i, yard) in yards.iter().enumerate() {
        let world = &mut s.sim.world;
        let leaks = loaded(world, yard).then(|| way(world, yard)).flatten();
        // Nobody stands at the first one, or a dam has been opened since.
        if i == 0 && held == Some(0) || leaks.is_some() {
            let through = leaks.unwrap_or_else(|| (0..DEEP).map(|b| yard.at(LONG / 2, b, 0)).map(|c| [c[0], c[2]]).collect());
            burst(world, &through);
            ruin(world, yard);
            s.all(Cue::At(Tone::Splash, yard.middle().map(|v| v as f32), 1.5, 90.0));
        }
    }
    if held == Some(1) {
        night::breaks(s);
        // Whoever has chosen water for the first light was told of this.
        if way_of_power == Some(0) {
            let world = &mut s.sim.world;
            let wheels: Vec<_> = world.running.keys().copied().filter(|c| block::item(world.get_block(c[0], c[1], c[2])) == block::WATER_WHEEL).take(WHEELS).collect();
            wheels.iter().for_each(|c| world.set_block(c[0], c[1], c[2], block::AIR));
        }
    }
    let bridge = near.map(|c| near_stop(s, c)).unwrap_or_default();
    Some(if held == Some(0) { line("The lower houses are lost, and the bridge near {} is gone.").name(bridge) } else { line("The bridge near {} is gone.").name(bridge) })
}
