//! The campaign as a guest of a server without a window: the letter, a talk
//! with Jorin, and after a restart of the server the story stands as before.

use core::sync::atomic::{AtomicU32, Ordering};

use super::{Demo, Scene};
use crate::block;
use crate::life::path;
use crate::life::village::NAMES;
use crate::life::Species;
use crate::math::*;
use crate::net::server::Absent;
use crate::state::GameState;
use crate::world::World;

const FORGER: &str = "/Applications/Forger.app/Forger";
/// Second in which the server is told to stop.
const STOPS: u32 = 52;

/// Second of the last talk, and how many there were.
static LAST: AtomicU32 = AtomicU32::new(0);
static TALKS: AtomicU32 = AtomicU32::new(0);

/// Start the server beside this game.
pub fn begin() {
    crate::net::keys::keep("server.conf", "world = Eikdal\nsave = 10\n");
    prepare();
    anyos_std::process::spawn_here(FORGER, "Forger --server");
    anyos_std::process::sleep(6000);
}

/// A world in which the first task is done, and this player has been there
/// before with what Jorin waits for.
fn prepare() -> Option<()> {
    let summary = crate::campaign::create("Eikdal", 42)?;
    let mut snapshot = crate::save::load_world(&summary.id)?;
    let mut told = snapshot.story.as_ref()?.pack();
    told[0] |= 1;
    snapshot.story = crate::story::Story::unpack(&told);
    let mut world = World::with_land(summary.seed, summary.land);
    world.load_start();
    let (x, y, z) = world.spawn();
    let mut things = crate::inventory::Inventory::new();
    things.gain(block::IRON_ORE, 40);
    things.gain(block::COAL_ORE, 60);
    let name = crate::settings::GameSettings::load(true).name();
    snapshot.guests.push(Absent { name, pos: [x, y, z], counts: things.counts_snapshot(), home: None });
    crate::save::save_world_snapshot(&snapshot).then_some(())
}

/// The server once more, when the first one is gone.
pub fn again() {
    anyos_std::process::sleep(6000);
    crate::net::alone::run("");
}

pub fn scene() -> Demo {
    Demo::of(Scene::Together)
}

pub(super) fn work(s: &mut GameState, second: u32, new: bool) {
    let at = crate::session::place(s);
    let jorin = s.sim.life.creatures.iter().find(|c| c.species == Species::Villager && NAMES[c.master as u8 as usize % NAMES.len()] == "Jorin").map(|c| (c.id, c.pos));
    if new && second % 3 == 0 {
        let story = s.campaign.as_ref().map(|c| (c.tale.as_ref().map(|t| t.who), c.story.open().map(|t| t.name).collect::<alloc::vec::Vec<_>>(), c.board.as_ref().map_or(0, |b| b.rows.len())));
        anyos_std::println!("forger: together {}s story {:?} jorin {:?} at {:?} coal {}", second, story, jorin, at, s.inventory.count(block::COAL_ORE));
    }
    s.player.forward = false;
    if (9..STOPS).contains(&second) && TALKS.load(Ordering::Relaxed) < 3 {
        if new && second == 9 {
            crate::campaign::close(s);
        }
        let Some((_, pos)) = jorin else { return };
        let way = sub(pos, at);
        // Along a way around the houses.
        let next = path::find(&s.sim.world, cell(at), cell(pos), 1, 2).first().map(|c| crate::sim::middle(*c)).filter(|_| length(way) > 3.0).unwrap_or(pos);
        let step = sub(next, at);
        s.player.yaw = atan2(step[0], -step[2]);
        s.player.pitch = 0.0;
        if length(way) > 2.4 {
            s.player.forward = true;
        } else if new && second >= LAST.load(Ordering::Relaxed) + 5 && crate::session::speak(s) {
            LAST.store(second, Ordering::Relaxed);
            TALKS.fetch_add(1, Ordering::Relaxed);
        }
    }
    if new && second == STOPS {
        anyos_std::process::spawn_here(FORGER, "Forger --tell=stop");
        anyos_std::process::spawn_here(FORGER, "Forger --together-again");
    }
}
