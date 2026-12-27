//! What a world keeps: everything that stands, lives and burns in it comes
//! back from the disk as it was, for a game with a window and a server alone.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
#[path = "../../apps/forger/src/tokamak.rs"]
mod tokamak;
#[path = "../../apps/forger/src/reactor.rs"]
mod reactor;
#[path = "../../apps/forger/src/research.rs"]
mod research;
#[path = "../../apps/forger/src/lab.rs"]
mod lab;
#[path = "../../apps/forger/src/archery.rs"]
mod archery;
#[path = "../../apps/forger/src/angling.rs"]
mod angling;
#[path = "../../apps/forger/src/fire.rs"]
mod fire;
#[path = "../../apps/forger/src/hearth.rs"]
mod hearth;
#[path = "../../apps/forger/src/block.rs"]
mod block;
#[path = "../../apps/forger/src/circuit.rs"]
mod circuit;
#[path = "../../apps/forger/src/inventory.rs"]
mod inventory;
#[path = "../../apps/forger/src/life.rs"]
mod life;
#[path = "../../apps/forger/src/math.rs"]
mod math;
#[path = "../../apps/forger/src/net.rs"]
mod net;
#[path = "../../apps/forger/src/noise.rs"]
mod noise;
#[path = "../../apps/forger/src/rest.rs"]
mod rest;
#[path = "../../apps/forger/src/plants.rs"]
mod plants;
#[path = "../../apps/forger/src/physics.rs"]
mod physics;
#[path = "../../apps/forger/src/machines.rs"]
mod machines;
#[path = "../../apps/forger/src/sim.rs"]
mod sim;
#[path = "../../apps/forger/src/diving.rs"]
mod diving;
#[path = "../../apps/forger/src/survival.rs"]
mod survival;
#[path = "../../apps/forger/src/weather.rs"]
mod weather;
#[path = "../../apps/forger/src/land.rs"]
mod land;
#[path = "../../apps/forger/src/relief.rs"]
mod relief;
#[path = "../../apps/forger/src/world.rs"]
mod world;
#[path = "../../apps/forger/src/beacon.rs"]
mod beacon;
#[path = "../../apps/forger/src/story.rs"]
mod story;
#[path = "../../apps/forger/src/campaign.rs"]
mod campaign;

#[path = "../../apps/forger/src/save.rs"]
mod save;
#[path = "../../apps/forger/src/goals.rs"]
mod goals;
#[path = "../../libs/stdlib/src/collections/mod.rs"]
pub mod collections;
#[path = "../../libs/stdlib/src/json.rs"]
pub mod json;
#[path = "../../libs/stdlib/src/hashmap.rs"]
pub mod hashmap;

/// The system, with a disk in memory.
pub use std::println;
pub mod sys {
    pub fn uptime_ms() -> u32 {
        1000
    }
}
pub mod env {
    pub fn get(_: &str, buf: &mut [u8]) -> u32 {
        buf[..5].copy_from_slice(b"/home");
        5
    }
}
pub mod i18n {
    pub fn t(text: &str) -> &str {
        text
    }
}
pub mod fs {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    thread_local!(static DISK: RefCell<BTreeMap<String, String>> = RefCell::default());
    pub fn mkdir(_: &str) -> u32 {
        0
    }
    pub fn read_to_string(path: &str) -> Result<String, ()> {
        DISK.with(|d| d.borrow().get(path).cloned().ok_or(()))
    }
    pub fn write_bytes(path: &str, data: &[u8]) -> Result<(), ()> {
        DISK.with(|d| d.borrow_mut().insert(path.into(), String::from_utf8(data.to_vec()).unwrap()));
        Ok(())
    }
}
mod files {
    pub fn replace(path: &str, data: &[u8], _: bool) -> bool {
        crate::fs::write_bytes(path, data).is_ok()
    }
}
mod player {
    pub const EYE_HEIGHT: f32 = 1.62;
}
mod render {
    pub fn hour(_: u32) -> f32 {
        9.0
    }
    pub fn dark(_: f32) -> bool {
        false
    }
    pub mod smoke {
        pub struct Disc {
            pub pos: [f32; 3],
            pub wide: f32,
            pub high: f32,
            pub light: f32,
            pub dense: f32,
        }
    }
}

use life::Species;
use save::{load_world, save_world_snapshot, WorldSnapshot};
use sim::{plant, ring, steam, Sim};
use world::World;

/// The simulation of a stored world, as the game and the server start it.
fn awake(id: &str) -> (WorldSnapshot, Sim) {
    let mut snapshot = load_world(id).expect("a world");
    let mut world = World::with_land(snapshot.summary.seed, snapshot.summary.land);
    world.modifications = std::mem::take(&mut snapshot.modifications);
    let mut sim = Sim::new(world);
    snapshot.wake(&mut sim);
    (snapshot, sim)
}

fn text(id: &str) -> String {
    fs::read_to_string(&format!("{}/worlds/{}/world.json", save::data_root(), id)).unwrap()
}

#[test]
fn everything_comes_back_and_nothing_is_lost_by_saving_again() {
    let summary = save::create_world("Eikdal", 42, true).unwrap();
    let (mut snapshot, mut sim) = awake(&summary.id);
    let at = [4, 80, 4];
    sim.world.modifications.insert((4, 80, 4), block::BRICK);
    // An animal that belongs to somebody, and one that is wild.
    let sheep = sim.life.add(Species::Woolly, [6.5, 80.0, 6.5]);
    (sheep.farm.kept, sheep.farm.full, sheep.health) = (true, 77.0, 5.0);
    sim.life.add(Species::Boar, [9.5, 80.0, 9.5]);
    sim.science.research.deeds[0] = 7;
    sim.science.made = 0b1010;
    sim.science.visited.insert([1, 2, 3]);
    let mut flask = lab::Vessel::default();
    (flask.heat, flask.burner) = (61.0, 2);
    flask.stuff.insert(lab::Stuff::Water, 0.5);
    sim.labs.vessels.insert(at, flask);
    let mut core = reactor::Core::fresh();
    (core.heat, core.fuel) = (312.0, 0.75);
    sim.reactors.units.insert(at, plant::Unit::new(core));
    let mut fire = sim::firebox::Firebox::default();
    (fire.coal, fire.heat) = (12.0, 143.0);
    sim.boilers.units.insert(at, steam::Unit::new(fire));
    sim.rings.units.insert(at, ring::Unit::new(tokamak::Ring::new(), Default::default()));
    sim.machines.lifts.told.insert(at, 9.0);
    let fires = [hearth::Fire { at: [5, 80, 4], left: 31.5, food: Some((block::MEAT, 0.5)) }, hearth::Fire { at: [9, 80, 4], left: 12.0, food: None }];
    sim.hearths.restore(&fires);
    snapshot.keep(&sim);
    assert!(save_world_snapshot(&snapshot));
    let first = text(&summary.id);

    let (mut again, sim) = awake(&summary.id);
    assert_eq!(sim.world.modifications.get(&(4, 80, 4)), Some(&block::BRICK));
    let kept: Vec<_> = sim.life.creatures.iter().filter(|c| c.farm.kept).collect();
    assert_eq!(kept.iter().map(|c| (c.species, c.farm.full, c.health)).collect::<Vec<_>>(), [(Species::Woolly, 77.0, 5.0)]);
    assert_eq!((sim.science.research.deeds[0], sim.science.made), (7, 0b1010));
    assert!(sim.science.visited.contains(&[1, 2, 3]));
    assert_eq!((sim.labs.vessels[&at].heat, sim.labs.vessels[&at].burner), (61.0, 2));
    assert_eq!((sim.reactors.units[&at].core.heat, sim.reactors.units[&at].core.fuel), (312.0, 0.75));
    assert_eq!((sim.boilers.units[&at].fire.coal, sim.boilers.units[&at].fire.heat), (12.0, 143.0));
    assert!(sim.rings.units.contains_key(&at));
    assert_eq!(sim.hearths.kept(), fires);

    // A server saves again and again, without anybody having been there.
    again.keep(&sim);
    assert!(save_world_snapshot(&again));
    assert_eq!(first, text(&summary.id));
}

#[test]
fn the_story_and_what_guests_own_come_back() {
    let summary = save::create_world("Eikdal", 42, true).unwrap();
    let mut snapshot = load_world(&summary.id).unwrap();
    let mut told = story::Story::default().pack();
    told[0] = 0b11;
    snapshot.story = story::Story::unpack(&told);
    let mut things = inventory::Inventory::new();
    things.gain(block::COAL_ORE, 60);
    snapshot.guests.push(net::server::Absent { name: "Runa".into(), pos: [1.0, 80.0, 2.0], counts: things.counts_snapshot(), home: Some([3, 80, 3]) });
    assert!(save_world_snapshot(&snapshot));
    let back = load_world(&summary.id).unwrap();
    assert_eq!(back.story.map(|s| s.pack()), Some(told));
    let runa = &back.guests[0];
    assert_eq!((runa.name.as_str(), runa.pos, runa.home), ("Runa", [1.0, 80.0, 2.0], Some([3, 80, 3])));
    assert_eq!(runa.counts, things.counts_snapshot());
}

/// Worlds of earlier versions, given by hand: WORLDS=a.json,b.json.
#[test]
fn old_worlds_still_open() {
    for file in std::env::var("WORLDS").unwrap_or_default().split(',').filter(|f| !f.is_empty()) {
        fs::write_bytes(&format!("{}/worlds/old/world.json", save::data_root()), &std::fs::read(file).unwrap()).unwrap();
        let Some(old) = load_world("old") else {
            println!("{} cannot be read", file);
            continue;
        };
        let (mut snapshot, sim) = awake("old");
        println!("{}: {} cells, {} animals, {} trains", file, old.modifications.len(), old.animals.len(), old.trains.len());
        assert_eq!((sim.world.modifications.len(), sim.rails.trains.len()), (old.modifications.len(), old.trains.len()));
        snapshot.keep(&sim);
        assert_eq!(snapshot.animals.len(), old.animals.len());
    }
}
