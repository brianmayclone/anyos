//! What a world keeps: everything that stands, lives and burns in it comes
//! back from the disk as it was, for a game with a window and a server alone.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
extern crate self as libforger;
#[path = "../../libs/libforger/src/snapshot.rs"]
mod snapshot;
#[path = "../../libs/libforger/src/tokamak.rs"]
mod tokamak;
#[path = "../../libs/libforger/src/reactor.rs"]
mod reactor;
#[path = "../../libs/libforger/src/research.rs"]
mod research;
#[path = "../../libs/libforger/src/lab.rs"]
mod lab;
#[path = "../../libs/libforger/src/archery.rs"]
mod archery;
#[path = "../../libs/libforger/src/angling.rs"]
mod angling;
#[path = "../../libs/libforger/src/fire.rs"]
mod fire;
#[path = "../../libs/libforger/src/hearth.rs"]
mod hearth;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/circuit.rs"]
mod circuit;
#[path = "../../libs/libforger/src/inventory.rs"]
mod inventory;
#[path = "../../libs/libforger/src/life.rs"]
mod life;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/net.rs"]
mod net;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/rest.rs"]
mod rest;
#[path = "../../libs/libforger/src/clock.rs"]
mod clock;
#[path = "../../libs/libforger/src/plants.rs"]
mod plants;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/machines.rs"]
mod machines;
#[path = "../../libs/libforger/src/sim.rs"]
mod sim;
#[path = "../../libs/libforger/src/diving.rs"]
mod diving;
#[path = "../../libs/libforger/src/survival.rs"]
mod survival;
#[path = "../../libs/libforger/src/weather.rs"]
mod weather;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;
#[path = "../../libs/libforger/src/beacon.rs"]
mod beacon;
#[path = "../../libs/libforger/src/story.rs"]
mod story;
#[path = "../../libs/libforger/src/campaign.rs"]
mod campaign;
#[path = "../../libs/libforger/src/outside.rs"]
mod outside;

#[path = "../../apps/forger/src/save.rs"]
mod save;
#[path = "../../libs/libforger/src/goals.rs"]
mod goals;
#[path = "../../libs/stdlib/src/collections/mod.rs"]
pub mod collections;
#[path = "../../libs/stdlib/src/json.rs"]
pub mod json;
#[path = "../../libs/stdlib/src/hashmap.rs"]
pub mod hashmap;

/// The system, with a disk in memory.
pub use std::println;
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
    pub fn read_to_string(path: &str) -> std::io::Result<String> {
        let data = DISK.with(|d| d.borrow().get(path).cloned()).ok_or(std::io::ErrorKind::NotFound)?;
        if UNREADABLE.with(|s| s.borrow().as_str() == path) {
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        Ok(data)
    }
    pub fn write_bytes(path: &str, data: &[u8]) -> Result<(), ()> {
        if STUCK.with(|s| s.borrow().as_str() == path) {
            return Err(());
        }
        DISK.with(|d| d.borrow_mut().insert(path.into(), String::from_utf8(data.to_vec()).unwrap()));
        Ok(())
    }
    pub fn unlink(path: &str) -> u32 {
        if STUCK.with(|s| s.borrow().as_str() == path) {
            return u32::MAX;
        }
        DISK.with(|d| d.borrow_mut().remove(path)).map_or(u32::MAX, |_| 0)
    }
    pub fn stat(path: &str, _: &mut [u32; 7]) -> u32 {
        DISK.with(|d| if d.borrow().contains_key(path) { 0 } else { u32::MAX })
    }
    /// All files whose path has this in it.
    pub fn with(part: &str) -> Vec<String> {
        DISK.with(|d| d.borrow().keys().filter(|k| k.contains(part)).cloned().collect())
    }
    thread_local!(pub static UNREADABLE: RefCell<String> = RefCell::default());
    thread_local!(pub static STUCK: RefCell<String> = RefCell::default());
}
#[path = "../../apps/forger/src/files.rs"]
mod files;
#[path = "../../libs/libforger/src/gait.rs"]
mod gait;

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
    for (y, id, amount) in [(81, block::WATER, 0.75), (82, block::AIR, 0.25)] {
        sim.world.set_block(4, y, 4, id);
        sim.world.catch_rain([4, y, 4], amount);
    }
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
    assert_eq!(sim.world.rain.stored[&[4, 81, 4]], 0.75);
    assert_eq!(sim.world.rain.stored[&[4, 82, 4]], 0.25);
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
fn draining_old_water_keeps_its_level_and_leaves_untracked_pools_alone() {
    let summary = save::create_world("Pool", 42, true).unwrap();
    let mut old = load_world(&summary.id).unwrap();
    for x in 3..=5 {
        old.modifications.insert((x, 180, 8), block::WATER);
    }
    // Worlds from before rain have no levels, including for excavated air.
    old.modifications.insert((6, 180, 8), block::AIR);
    assert!(save_world_snapshot(&old));
    let (mut old, sim) = awake(&summary.id);
    assert!(sim.world.rain.stored.is_empty());
    old.keep(&sim);
    old.rain.insert([3, 180, 8], 0.75);
    old.rain.insert([4, 180, 8], 1.0);
    assert!(save_world_snapshot(&old));
    let (_, mut sim) = awake(&summary.id);
    sim.world.generate_chunk(0, 0);
    assert_eq!(sim.world.rain.stored, old.rain);
    assert_eq!(sim.world.get_block(3, 180, 8), block::WATER);
    assert_eq!(sim.world.water_top(3, 180, 8), Some(180.75));
    assert_eq!(sim.world.get_block(4, 180, 8), block::WATER);
    assert_eq!(sim.world.get_block(5, 180, 8), block::WATER);
    assert_eq!(sim.world.get_block(6, 180, 8), block::AIR);
}

#[test]
fn a_partly_levelled_trench_resumes_when_its_chunk_returns() {
    let summary = save::create_world("Trench", 42, true).unwrap();
    let (mut snapshot, mut sim) = awake(&summary.id);
    for (x, z) in [(7, 8), (10, 8), (8, 7), (8, 9), (9, 7), (9, 9)] {
        sim.world.set_block(x, 180, z, block::STONE);
    }
    let left = [8, 180, 8];
    let right = [9, 180, 8];
    for (cell, level) in [(left, 0.8123457), (right, 0.1876543)] {
        sim.world.set_block(cell[0], 179, 8, block::STONE);
        sim.world.set_block(cell[0], 180, 8, block::AIR);
        sim.world.catch_rain(cell, level);
    }
    snapshot.keep(&sim);
    assert!(save_world_snapshot(&snapshot));
    let (mut snapshot, mut loaded) = awake(&summary.id);
    let world = &mut loaded.world;
    assert_eq!(world.rain.stored, sim.world.rain.stored);
    world.generate_chunk(0, 0);
    assert_eq!(world.water_top(9, 180, 8), Some(180.0 + sim.world.rain.stored[&right]));
    for _ in 0..120 {
        world.collect_rain(0.0, 1.0 / 60.0);
    }
    let levels = &world.rain.stored;
    assert!(levels[&right] > sim.world.rain.stored[&right]);
    assert!(levels[&left] < sim.world.rain.stored[&left]);
    snapshot.keep(&loaded);
    assert!(save_world_snapshot(&snapshot));
    let (_, again) = awake(&summary.id);
    assert_eq!(again.world.rain.stored, loaded.world.rain.stored);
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
    snapshot.guests.push(net::server::Absent { name: "Runa".into(), pos: [1.0, 80.0, 2.0], counts: things.counts_snapshot(), home: Some([3, 80, 3]), deaths: 4, dead: true });
    assert!(save_world_snapshot(&snapshot));
    let back = load_world(&summary.id).unwrap();
    assert_eq!(back.story.map(|s| s.pack()), Some(told));
    let runa = &back.guests[0];
    assert_eq!((runa.name.as_str(), runa.pos, runa.home), ("Runa", [1.0, 80.0, 2.0], Some([3, 80, 3])));
    assert_eq!(runa.counts, things.counts_snapshot());
    assert_eq!((runa.deaths, runa.dead), (4, true));
    // Whoever leaves while dead reads of it again.
    snapshot.player.vitals.deaths = 3;
    snapshot.player.vitals.dead = Some(survival::Cause::Lava);
    assert!(save_world_snapshot(&snapshot));
    let vitals = load_world(&summary.id).unwrap().player.vitals;
    assert_eq!((vitals.deaths, vitals.dead), (3, Some(survival::Cause::Lava)));
    snapshot.player.vitals.rescue();
    assert!(save_world_snapshot(&snapshot));
    assert_eq!(load_world(&summary.id).unwrap().player.vitals.dead, None);
}

#[test]
fn a_deleted_world_is_gone_and_the_others_stay() {
    let first = save::create_world("Eikdal", 42, true).unwrap();
    let second = save::create_world("Eikdal", 43, true).unwrap();
    let folder = |id: &str| format!("{}/worlds/{}/", save::data_root(), id);
    for name in ["host.conf", "names.txt", "names.txt.new", "world.format1.json"] {
        fs::write_bytes(&format!("{}{}", folder(&first.id), name), b"{}").unwrap();
    }
    let ids = || save::load_world_summaries().into_iter().map(|w| w.id).collect::<Vec<_>>();

    // The disk refuses: the world stays in the list, and can still be played.
    fs::STUCK.with(|s| *s.borrow_mut() = format!("{}host.conf", folder(&first.id)));
    assert!(!save::delete_world(&first.id));
    assert_eq!(ids(), [second.id.clone(), first.id.clone()]);
    assert!(load_world(&first.id).is_some());
    fs::STUCK.with(|s| s.borrow_mut().clear());

    assert!(save::delete_world(&first.id));
    assert_eq!(ids(), [second.id.clone()]);
    assert_eq!(fs::with(&folder(&first.id)), [""; 0]);
    assert_eq!(load_world(&second.id).unwrap().summary.seed, 43);
    // What is not in the list is never touched.
    assert!(!save::delete_world(&first.id) && !save::delete_world("../worlds"));
    // A new world of that name begins anew.
    assert_eq!(save::create_world("Eikdal", 44, true).unwrap().id, first.id);
    assert_eq!(load_world(&first.id).unwrap().summary.seed, 44);
    assert_eq!(fs::with(&folder(&first.id)).len(), 1);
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
        assert!(save_world_snapshot(&old));
        let reopened = load_world("old").expect("saved world");
        assert_eq!(reopened.modifications, old.modifications, "{file}");
        let (mut snapshot, sim) = awake("old");
        println!("{}: {} cells, {} animals, {} trains", file, old.modifications.len(), old.animals.len(), old.trains.len());
        assert_eq!((sim.world.modifications.len(), sim.rails.trains.len()), (old.modifications.len(), old.trains.len()));
        snapshot.keep(&sim);
        assert_eq!(snapshot.animals.len(), old.animals.len());
    }
}

#[test]
fn older_worlds_keep_the_first_original_and_upgrade_on_save() {
    let path = save::world_file_path("old");
    let backup = save::original_path("old", 1);
    let old = br#"{"seed":71,"modifications":[{"x":-3,"y":68,"z":2,"id":1}]}"#;
    fs::write_bytes(&path, old).unwrap();
    let world = load_world("old").unwrap();
    assert_eq!(world.summary.name, "old");
    assert_eq!((world.summary.seed, world.summary.land), (71, 0));
    assert_eq!(world.player.hour, 8.5);
    assert_eq!(world.modifications[&(-3, 68, 2)], 1);
    assert_eq!(text("old").as_bytes(), old);
    assert_eq!(fs::read_to_string(&backup).unwrap().as_bytes(), old);

    fs::write_bytes(&path, br#"{"format":1,"seed":72}"#).unwrap();
    assert_eq!(load_world("old").unwrap().summary.seed, 72);
    assert!(save_world_snapshot(&world));
    let saved = json::Value::parse(&text("old")).unwrap();
    assert_eq!(saved["format"].as_u64(), Some(3));
    assert_eq!(saved["blocks"].as_str(), Some("-3,68,2,1;"));
    assert_eq!(load_world("old").unwrap().modifications, world.modifications);
    assert_eq!(fs::read_to_string(&backup).unwrap().as_bytes(), old);
}

#[test]
fn a_backup_must_be_readable_after_writing_and_on_retry() {
    let path = save::world_file_path("verify");
    let backup = save::original_path("verify", 1);
    let old = r#"{"seed":71}"#;
    let later = r#"{"seed":72}"#;
    fs::write_bytes(&path, old.as_bytes()).unwrap();
    fs::UNREADABLE.with(|s| *s.borrow_mut() = backup.clone());
    assert!(load_world("verify").is_none());
    assert_eq!(text("verify"), old);

    // A later attempt must not replace the first copy on a read error.
    fs::write_bytes(&path, later.as_bytes()).unwrap();
    assert!(load_world("verify").is_none());
    assert_eq!(text("verify"), later);
    fs::UNREADABLE.with(|s| s.borrow_mut().clear());
    assert_eq!(fs::read_to_string(&backup).unwrap(), old);
    assert_eq!(load_world("verify").unwrap().summary.seed, 72);
    assert_eq!(fs::read_to_string(&backup).unwrap(), old);
}

/// Which chunks stay as they were is settled once, and never again.
#[test]
fn an_old_world_remembers_what_stays_as_it_was() {
    fs::write_bytes(&save::world_file_path("holes"), br#"{"format":2,"seed":7,"land":7,"modifications":[{"x":900,"y":70,"z":20,"id":1}]}"#).unwrap();
    let mut first = load_world("holes").unwrap();
    assert_eq!(first.kept, None);
    let world = first.world();
    assert!(world.lines.kept.holds(56, 1) && world.lines.kept.holds(55, 0) && !world.lines.kept.holds(80, 1));
    first.keep(&Sim::new(world));
    first.modifications.insert((1300, 70, 20), block::BRICK);
    assert!(save_world_snapshot(&first));
    let mut again = load_world("holes").unwrap();
    assert!(again.kept.is_some() && again.kept == first.kept);
    assert!(!again.world().lines.kept.holds(81, 1));
    // A new world has nothing to keep.
    let new = save::create_world("New", 7, true).unwrap();
    assert_eq!(load_world(&new.id).unwrap().kept, Some(Vec::new()));
}

#[test]
fn an_unusable_backup_is_not_replaced() {
    let path = save::world_file_path("occupied");
    let backup = save::original_path("occupied", 1);
    let old = r#"{"seed":71}"#;
    fs::write_bytes(&path, old.as_bytes()).unwrap();
    for other in ["", "{", r#"{"format":2,"seed":72}"#] {
        fs::write_bytes(&backup, other.as_bytes()).unwrap();
        assert!(load_world("occupied").is_none());
        assert_eq!(text("occupied"), old);
        assert_eq!(fs::read_to_string(&backup).unwrap(), other);
    }
}

#[test]
fn an_old_world_can_be_retried_after_a_failed_backup() {
    let path = save::world_file_path("retry");
    let backup = save::original_path("retry", 1);
    let old = r#"{"format":1,"seed":73}"#;
    fs::write_bytes(&path, old.as_bytes()).unwrap();

    fs::STUCK.with(|s| *s.borrow_mut() = backup.clone());
    let blocked = load_world("retry");
    fs::STUCK.with(|s| s.borrow_mut().clear());
    assert!(blocked.is_none());
    assert_eq!(text("retry"), old);
    assert!(fs::read_to_string(&backup).is_err());

    let world = load_world("retry").unwrap();
    assert_eq!(world.summary.seed, 73);
    assert_eq!(text("retry"), old);
    assert_eq!(fs::read_to_string(&backup).unwrap(), old);
    assert!(save_world_snapshot(&world));
    assert_eq!(json::Value::parse(&text("retry")).unwrap()["format"].as_u64(), Some(3));
    assert_eq!(load_world("retry").unwrap().summary.seed, 73);
    assert_eq!(fs::read_to_string(&backup).unwrap(), old);
}

#[test]
fn damaged_and_future_worlds_are_left_alone() {
    let path = save::world_file_path("unknown");
    let folder = format!("{}/worlds/unknown/", save::data_root());
    for input in [
        r#"{"seed":"#,
        "null", "true", "42", r#""world""#, "[]",
        r#"{"format":4,"seed":42}"#,
        r#"{"format":4294967297}"#,
        r#"{"format":4294967298}"#,
        r#"{"format":2.5}"#,
        r#"{"format":0}"#,
        r#"{"format":-1}"#,
        r#"{"format":null}"#,
        r#"{"format":"2"}"#,
        r#"{"format":false}"#,
        r#"{"format":[]}"#,
        r#"{"format":{}}"#,
    ] {
        fs::write_bytes(&path, input.as_bytes()).unwrap();
        assert!(load_world("unknown").is_none(), "{input}");
        assert_eq!(text("unknown"), input, "{input}");
        assert_eq!(fs::with(&folder), [path.as_str()], "{input}");
    }
}

#[test]
fn only_legacy_worlds_get_an_original_copy() {
    for (id, input, legacy) in [
        ("unversioned", r#"{"seed":71}"#, true),
        ("legacy", r#"{"format":1,"seed":71}"#, true),
        ("decimal", r#"{"format":1.0,"seed":71}"#, true),
        ("previous", r#"{"format":2,"seed":71}"#, true),
        ("current", r#"{"format":3,"seed":71}"#, false),
        ("exponent", r#"{"format":3e0,"seed":71}"#, false),
    ] {
        let path = save::world_file_path(id);
        fs::write_bytes(&path, input.as_bytes()).unwrap();
        let world = load_world(id).unwrap();
        assert_eq!(world.summary.seed, 71, "{input}");
        assert_eq!(text(id), input);
        assert!(save_world_snapshot(&world));
        assert_eq!(load_world(id).unwrap().summary.seed, 71, "{input}");
        if legacy {
            assert_eq!(fs::read_to_string(&save::original_path(id, if id == "previous" { 2 } else { 1 })).unwrap(), input);
        } else {
            assert_eq!(fs::with(&format!("{}/worlds/{id}/", save::data_root())), [path]);
        }
    }
}

#[test]
fn an_old_campaign_keeps_its_original_land() {
    for version in [land::STORY, land::EIKDAL] {
        let of = land::Origin { seed: 44, land: version };
        let summary = save::create("Eikdal", of, true, Vec::new(), Some(story::Story::default())).unwrap();
        let snapshot = load_world(&summary.id).unwrap();
        assert_eq!(snapshot.summary.land, version);
        assert!(save_world_snapshot(&snapshot));
        let back = load_world(&summary.id).unwrap();
        assert_eq!(back.summary.land, version);
        assert!(back.story.is_some());
    }
}

#[test]
fn desert_recovery_survives_reload_and_treatment() {
    let summary = save::create_world("Dunes", 42, true).unwrap();
    let mut snapshot = load_world(&summary.id).unwrap();
    assert_eq!(snapshot.player.vitals.recovering, 0.0);
    snapshot.player.vitals.strike(12.0, survival::Cause::Snake);
    assert!(save_world_snapshot(&snapshot));
    let mut again = load_world(&summary.id).unwrap();
    assert_eq!(again.player.vitals.recovering, 12.0);
    again.player.vitals.treat(block::BANDAGE, survival::food(block::BANDAGE).unwrap());
    assert!(save_world_snapshot(&again));
    assert_eq!(load_world(&summary.id).unwrap().player.vitals.recovering, 0.0);
}
