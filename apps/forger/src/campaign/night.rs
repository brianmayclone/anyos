//! Who takes the light: a mast falls far away, and somebody comes in the
//! nights after it until they are caught.

use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};

use super::{floor3, near_stop, tale, Speaker};
use crate::block;
use crate::life::errand::Errand;
use crate::life::{ground, village::LEVIN, Species};
use crate::math::*;
use crate::physics::Cell;
use crate::render;
use crate::session::{place, say};
use crate::state::GameState;
use crate::story::tasks::{Need, DARK, WATCH};
use crate::story::Who;
use crate::world::World;

/// Seconds in the dark beside a line until somebody comes, and between two
/// visits.
const WAITS: f32 = 25.0;
/// How far from the player the mast stands.
const FROM: f32 = 20.0;
const TO: f32 = 52.0;
/// Seconds until the villages have noticed that a line is broken.
const NOTICE: f32 = 12.0;
/// He gives up if the way to a mast takes longer.
const LOST: f32 = 40.0;
/// Blocks around a well where he does not dare to come.
const STREETS: i32 = 44;

#[derive(Default)]
pub struct Night {
    wait: f32,
    /// Seconds the light still counts as gone.
    pub hold: f32,
    pub caught: bool,
    told: bool,
    /// Seconds he has been on his way.
    out: f32,
}

fn gap(a: Cell, b: V3) -> f32 {
    length([a[0] as f32 + 0.5 - b[0], 0.0, a[2] as f32 + 0.5 - b[2]])
}

/// The lowest cell of the mast with this head.
fn foot(world: &World, head: Cell) -> Cell {
    let mut c = head;
    while block::item(crate::circuit::at(world, [c[0], c[1] - 1, c[2]])) == block::POLE {
        c[1] -= 1;
    }
    c
}

/// Saw a mast off. The stump stays.
fn fell(world: &mut World, head: Cell) {
    let low = foot(world, head);
    for y in low[1]..=head[1] {
        world.set_block(head[0], y, head[2], if y == low[1] && y < head[1] { block::WOOD_LOG } else { block::AIR });
    }
}

/// The light goes out: a mast of the line falls where nobody is.
pub fn breaks(s: &mut GameState) {
    let at = place(s);
    let world = &s.sim.world;
    // Out of sight, but not at the other end of the land.
    let live = world.poles.iter().filter(|c| crate::circuit::at(world, **c) == block::POLE_ON);
    let far = |c: &Cell| (gap(*c, at) - 420.0).abs() + if gap(*c, at) < 120.0 { 10_000.0 } else { 0.0 };
    let Some(&head) = live.min_by(|a, b| far(a).total_cmp(&far(b))) else { return };
    fell(&mut s.sim.world, head);
    // Where masts stand close, wires reach across one that is missing.
    for _ in 0..8 {
        let near = s.sim.world.masts_near(head);
        let way = |c: &Cell| sub([c[0] as f32, 0.0, c[2] as f32], [head[0] as f32, 0.0, head[2] as f32]);
        let across = near.iter().find(|a| near.iter().any(|b| dot(way(a), way(b)) < 0.0 && s.sim.world.masts_near(**a).contains(b)));
        let Some(&next) = across else { break };
        fell(&mut s.sim.world, next);
    }
    if let Some(c) = &mut s.campaign {
        c.night.hold = NOTICE;
    }
    let near = near_stop(s, head);
    say(s, "", &tf("The light has gone out along the line. It must be broken near {}.", &[&near]));
}

fn levin(s: &mut GameState) -> Option<&mut crate::life::Creature> {
    s.sim.life.creatures.iter_mut().find(|c| c.species == Species::Villager && c.master == LEVIN as u32 && !c.is_down())
}

fn arrive(s: &mut GameState, at: Cell, errand: Option<Errand>) {
    let new = s.sim.life.add(Species::Villager, [at[0] as f32 + 0.5, at[1] as f32, at[2] as f32 + 0.5]);
    new.master = LEVIN as u32;
    new.mind.errand = errand;
}

/// Somebody steps out of the dark behind a mast they can get to.
fn comes(s: &mut GameState) -> bool {
    let at = place(s);
    let world = &s.sim.world;
    let lonely = |c: &Cell| world.village(c[0], c[2]).is_none_or(|v| (v.pos[0] - c[0]).abs().max((v.pos[2] - c[2]).abs()) > STREETS);
    let mut masts: Vec<Cell> = world.poles.iter().copied().filter(|c| (FROM..TO).contains(&gap(*c, at)) && world.is_loaded(c[0], c[2]) && lonely(c)).collect();
    masts.sort_by(|a, b| gap(*a, at).total_cmp(&gap(*b, at)));
    // A few of them are enough, every way is looked for.
    let found = masts.into_iter().take(4).find_map(|head| {
        let low = foot(world, head);
        let away = normalize([head[0] as f32 - at[0], 0.0, head[2] as f32 - at[2]]);
        let side = [-away[2], 0.0, away[0]];
        [(18.0, 0.0), (14.0, 9.0), (14.0, -9.0), (8.0, 0.0)].into_iter().find_map(|(on, by)| {
            let [x, _, z] = floor3(add([low[0] as f32, 0.0, low[2] as f32], add(scale(away, on), scale(side, by))));
            // On the ground, not on a roof or a bridge.
            let y = ground(world, x, z).filter(|y| world.is_loaded(x, z) && (y - world.height(x, z)).abs() <= 2)?;
            // Looking for a way takes time, so only where one is likely.
            if (y - low[1]).abs() > 5 {
                return None;
            }
            let way = crate::life::path::find(world, [x, y, z], low, 1, 2);
            let end = way.last()?;
            (0..3).all(|i| (end[i] - low[i]).abs() <= 1).then_some(([x, y, z], low))
        })
    });
    let Some((from, low)) = found else { return false };
    arrive(s, from, Some(Errand::Fells(low, 0.0)));
    true
}

/// Twice a second.
pub fn tick(s: &mut GameState, dt: f32) {
    let Some(c) = &mut s.campaign else { return };
    c.night.hold = (c.night.hold - dt).max(0.0);
    let wanted = c.story.open().any(|t| t.needs.contains(&Need::Catch));
    // From then on he waits at the station.
    let stays = c.story.is_done(WATCH);
    let told = c.night.told;
    let at = floor3(place(s));
    match levin(s).map(|l| (l.mind.errand, l.pos)) {
        Some((Some(Errand::Caught), _)) => {
            if let Some(l) = levin(s) {
                l.mind.errand = None;
            }
            if let Some(c) = &mut s.campaign {
                c.night.caught = true;
            }
            super::look(s);
            let task = s.campaign.as_ref().and_then(|c| c.story.business(Who::Levin, |_| 0));
            tale(s, Speaker::Cast(Who::Levin), task);
        }
        Some((Some(Errand::Fells(_, done)), pos)) if done > 0.0 => {
            if !told {
                say(s, "", t("Somebody is sawing at a mast close by."));
            }
            if let Some(sound) = &mut s.sound {
                sound.at(crate::audio::sounds::SAW, pos, 1.0, 40.0);
            }
            if let Some(c) = &mut s.campaign {
                c.night.told = true;
            }
        }
        Some((Some(Errand::Fells(..)), pos)) => {
            let from = place(s);
            let Some(c) = &mut s.campaign else { return };
            c.night.out += dt;
            if c.night.out > LOST && length(sub(pos, from)) > 14.0 {
                c.night.wait = 5.0;
                s.sim.life.creatures.retain(|c| c.mind.errand.is_none());
            }
        }
        Some((Some(Errand::Flees), _)) => {
            if let Some(c) = &mut s.campaign {
                c.night.wait = WAITS * 2.0;
            }
        }
        Some(_) => {}
        None if wanted => {
            let dark = render::dark(render::hour(anyos_std::sys::uptime_ms()));
            let Some(c) = &mut s.campaign else { return };
            (c.night.told, c.night.out) = (false, 0.0);
            c.night.wait = if dark { c.night.wait - dt } else { WAITS };
            if dark && c.night.wait <= 0.0 {
                c.night.wait = 5.0;
                comes(s);
            }
        }
        None if stays && s.sim.world.lines.at_stop(at) == Some(0) => {
            let Some([x, _, z]) = s.sim.world.lines.home() else { return };
            let free = [(-3, 4), (3, 4), (-3, -4), (5, 5), (0, 6)].into_iter().find_map(|(dx, dz)| ground(&s.sim.world, x + dx, z + dz).map(|y| [x + dx, y, z + dz]));
            if let Some(at) = free.filter(|c| s.sim.world.is_loaded(c[0], c[2])) {
                arrive(s, at, None);
            }
        }
        None => {}
    }
}

/// Whether a finished task lets the light go out.
pub fn after(s: &mut GameState, task: u8) {
    if task == DARK {
        breaks(s);
    }
}

pub fn lit(s: &GameState) -> u16 {
    let world = &s.sim.world;
    world.towns.keys().filter(|site| world.lit(**site)).count() as u16
}
