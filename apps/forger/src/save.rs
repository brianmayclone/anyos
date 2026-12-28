//! Worlds in files: list, create, load and store, and reading older formats. A
//! file is replaced as a whole, never written in place. The parts below know how
//! their own area is written.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::env;
use anyos_std::json::Value;

use crate::life::family::Genes;
use crate::plants::trees::Shoot;
use crate::block;
use crate::lab::{Stuff, Vessel};
use crate::weather::Kind;
use crate::life::village::Address;
use crate::life::farm::{Farm, Tie};
use crate::life::spider::{Nature, MOST};
use crate::life::{Creature, Order, Species};
use crate::math::V3;
use crate::physics::rail::Spot;
use crate::physics::train::{Car, Train};
use crate::net::server::Absent;
use core::fmt::Write;
use crate::inventory::{Inventory, HOTBAR_SLOTS};

#[path = "save/keep.rs"]
mod keep;
#[path = "save/fires.rs"]
mod fires;
#[path = "save/machines.rs"]
mod machines;
#[path = "save/charts.rs"]
mod charts;
#[path = "save/story.rs"]
mod story;
#[path = "save/lore.rs"]
mod lore;
#[path = "save/market.rs"]
mod market;
#[path = "save/science.rs"]
mod science;

#[derive(Clone)]
pub struct WorldSummary {
    pub id: String,
    pub name: String,
    pub seed: u32,
    /// How the land is made, 0 in saves of the first versions.
    pub land: u8,
}

/// Hour a world begins at, and one from a save without it.
const MORNING: f32 = 8.5;

#[derive(Clone, Copy)]
pub struct PlayerSnapshot {
    pub new_spawn: bool,
    /// Hour of the day in the world.
    pub hour: f32,
    pub vitals: crate::survival::Vitals,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub flying: bool,
}

#[derive(Clone)]
pub struct WorldSnapshot {
    pub summary: WorldSummary,
    pub player: PlayerSnapshot,
    pub inventory_counts: [u16; block::KINDS],
    pub inventory_hotbar: [block::Id; HOTBAR_SLOTS],
    pub inventory_selected_slot: usize,
    pub modifications: BTreeMap<(i32, i32, i32), block::Id>,
    pub trains: Vec<Train>,
    /// The bed to wake up in.
    pub home: Option<[i32; 3]>,
    /// Guests of earlier games and what they own.
    pub guests: Vec<Absent>,
    pub helper: Option<HelperSnapshot>,
    /// Animals somebody looks after.
    pub animals: Vec<Animal>,
    /// Favours done for people of the villages.
    pub favours: BTreeMap<Address, u16>,
    pub markets: crate::life::market::Markets,
    pub charts: Vec<crate::land::hoard::Chart>,
    pub lifts: BTreeMap<[i32; 3], f32>,
    /// What helpers and night walkers have learnt.
    pub lore: crate::life::learn::Lore,
    /// Flasks and what is in them.
    pub labs: BTreeMap<[i32; 3], Vessel>,
    pub fires: Vec<crate::hearth::Fire>,
    pub science: crate::sim::science::Science,
    pub boilers: BTreeMap<[i32; 3], crate::sim::firebox::Firebox>,
    pub cores: BTreeMap<[i32; 3], crate::reactor::Core>,
    pub rings: science::Rings,
    /// Trees on their way up.
    pub shoots: Vec<Shoot>,
    pub goals: crate::goals::Goals,
    /// The campaign, in a world made for it.
    pub story: Option<crate::story::Story>,
    pub weather: Option<WeatherSnapshot>,
}

#[derive(Clone, Copy)]
pub struct WeatherSnapshot {
    pub season: f32,
    pub kind: Kind,
    pub wet: f32,
    pub snow: f32,
    pub stage: f32,
}

impl WeatherSnapshot {
    pub fn of(w: &crate::weather::Weather) -> Self {
        Self { season: w.season, kind: w.kind, wet: w.wet, snow: w.snow, stage: w.stage }
    }

    pub fn restore(&self, w: &mut crate::weather::Weather) {
        w.set(self.season, self.kind, self.wet, self.snow);
        w.stage = self.stage.clamp(-1.0, 1.0);
        w.settle();
    }
}

#[derive(Clone, Copy)]
pub struct HelperSnapshot {
    pub pos: V3,
    pub order: Order,
    pub load: Option<(block::Id, u16)>,
}

#[derive(Clone, Copy)]
pub struct Animal {
    pub species: Species,
    pub pos: V3,
    pub health: f32,
    pub farm: Farm,
    /// Only for spiders: what they are like, whose they are, and whether they
    /// wait.
    pub nature: Nature,
    pub owner: u32,
    pub stays: bool,
}

fn animal(v: &Value) -> Option<Animal> {
    let part = |k: &str| v[k].as_f64().unwrap_or(0.0).clamp(0.0, 1000.0) as f32;
    let species = Species::from_u8(v["species"].as_u64()?.min(255) as u8).filter(|s| s.is_animal())?;
    let post = v["post"].as_array().map(|c| {
        let n = |i: usize| c.get(i).and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        Tie::Post([n(0), n(1), n(2)])
    });
    let led = v["led"].as_bool().unwrap_or(false).then_some(Tie::Hand(crate::net::server::HOST));
    // Animals of older worlds: every third one is a male.
    let old = Genes { female: (part("x") + part("z")) as u32 % 3 != 0, ..Genes::default() };
    let genes = |k: &str| v[k].as_u64().and_then(|n| Genes::from_u8(n.min(255) as u8));
    let farm = Farm { genes: genes("genes").unwrap_or(old), sire: genes("sire").unwrap_or_default(), carries: part("carries"), kept: true, young: part("young"), full: part("full"), wares: part("wares"), tie: post.or(led).unwrap_or_default(), ..Farm::default() };
    // Only tame spiders are kept.
    let count = |k: &str, most: u8| v[k].as_u64().unwrap_or(0).min(most as u64) as u8;
    let nature = if species == Species::Spider { Nature { tame: true, stage: count("stage", MOST), plates: count("plates", 2), meals: count("meals", 9), nights: count("nights", 9), ..Nature::default() } } else { Nature::default() };
    let mut like = Creature::shown(0, species, [0.0; 3]);
    like.nature = nature;
    let owner = v["owner"].as_u64().map_or(0, |n| n.min(u32::MAX as u64) as u32);
    Some(Animal { species, pos: place(v), health: part("health").clamp(1.0, like.whole()), farm, nature, owner, stays: v["stays"].as_bool().unwrap_or(false) })
}

fn shoot(v: &Value) -> Option<Shoot> {
    let n = |k: &str| v[k].as_i64().unwrap_or(0) as i32;
    let goal = n("goal").clamp(1, 12);
    Some(Shoot { at: [n("x"), n("y"), n("z")], height: n("height").clamp(0, goal), goal, pine: v["pine"].as_bool()?, fast: false, wait: v["wait"].as_f64().unwrap_or(1.0).clamp(0.0, 60.0) as f32 })
}

fn set_shoot(s: &Shoot) -> Value {
    let mut item = Value::new_object();
    for (k, n) in ["x", "y", "z"].into_iter().zip(s.at).chain([("height", s.height), ("goal", s.goal)]) {
        item.set(k, (n as i64).into());
    }
    item.set("pine", s.pine.into());
    item.set("wait", (s.wait as f64).into());
    item
}

fn flask(v: &Value) -> Option<([i32; 3], Vessel)> {
    let mut vessel = Vessel { heat: v["heat"].as_f64()?.clamp(0.0, 1000.0) as f32, burner: v["burner"].as_u64().unwrap_or(0).min(2) as u8, ..Vessel::default() };
    for item in v["stuff"].as_array().into_iter().flatten() {
        let kind = item["kind"].as_u64().and_then(|n| Stuff::from_u8(n.min(255) as u8));
        if let Some(kind) = kind {
            vessel.stuff.insert(kind, item["amount"].as_f64().unwrap_or(0.0).clamp(0.0, 20.0) as f32);
        }
    }
    Some((["x", "y", "z"].map(|k| v[k].as_i64().unwrap_or(0) as i32), vessel))
}

fn set_flask(at: [i32; 3], v: &Vessel) -> Value {
    let mut item = Value::new_object();
    for (k, n) in ["x", "y", "z"].into_iter().zip(at) {
        item.set(k, (n as i64).into());
    }
    item.set("heat", (v.heat as f64).into());
    item.set("burner", (v.burner as i64).into());
    let mut stuff = Value::new_array();
    for (kind, amount) in &v.stuff {
        let mut part = Value::new_object();
        part.set("kind", (*kind as u8 as i64).into());
        part.set("amount", (*amount as f64).into());
        stuff.push(part);
    }
    item.set("stuff", stuff);
    item
}

fn set_animal(a: &Animal) -> Value {
    let mut item = Value::new_object();
    set_place(&mut item, a.pos);
    item.set("species", (a.species as u32).into());
    item.set("genes", (a.farm.genes.to_u8() as u32).into());
    item.set("sire", (a.farm.sire.to_u8() as u32).into());
    for (k, n) in [("health", a.health), ("young", a.farm.young), ("full", a.farm.full), ("wares", a.farm.wares), ("carries", a.farm.carries)] {
        item.set(k, (n.max(0.0) as f64).into());
    }
    if a.species == Species::Spider {
        for (k, n) in [("stage", a.nature.stage), ("plates", a.nature.plates), ("meals", a.nature.meals), ("nights", a.nature.nights)] {
            item.set(k, (n as u32).into());
        }
        item.set("owner", (a.owner as i64).into());
        item.set("stays", a.stays.into());
    }
    match a.farm.tie {
        Tie::Post(c) => {
            let mut post = Value::new_array();
            c.into_iter().for_each(|n| post.push((n as i64).into()));
            item.set("post", post);
        }
        Tie::Hand(crate::net::server::HOST) => item.set("led", true.into()),
        _ => {}
    }
    item
}

fn place(v: &Value) -> V3 {
    ["x", "y", "z"].map(|k| v[k].as_f64().unwrap_or(0.0) as f32)
}

fn set_place(v: &mut Value, pos: V3) {
    for (k, n) in ["x", "y", "z"].into_iter().zip(pos) {
        v.set(k, (n as f64).into());
    }
}

/// Changed blocks as "x,y,z,id;" in one text, quick to write and read.
/// Something to own, if a number of a save is one.
fn collectible(n: u64) -> Option<block::Id> {
    block::Id::try_from(n).ok().filter(|&id| block::is_collectible(id))
}

fn pack(blocks: &BTreeMap<(i32, i32, i32), block::Id>) -> String {
    let mut out = String::with_capacity(blocks.len() * 14);
    for (&(x, y, z), &id) in blocks {
        let _ = write!(out, "{},{},{},{};", x, y, z, id);
    }
    out
}

fn unpack(text: &str, blocks: &mut BTreeMap<(i32, i32, i32), block::Id>) {
    for entry in text.split(';') {
        let mut n = entry.split(',').map(|n| n.parse::<i32>().ok());
        if let (Some(Some(x)), Some(Some(y)), Some(Some(z)), Some(Some(id))) = (n.next(), n.next(), n.next(), n.next()) {
            if block::Id::try_from(id).is_ok_and(block::known) {
                blocks.insert((x, y, z), id as block::Id);
            }
        }
    }
}

pub fn data_root() -> String {
    let mut home_buf = [0u8; 256];
    let len = env::get("HOME", &mut home_buf);
    if len != u32::MAX && (len as usize) < home_buf.len() {
        if let Ok(home) = core::str::from_utf8(&home_buf[..len as usize]) {
            if !home.is_empty() {
                return format!("{}/.forger", home);
            }
        }
    }
    String::from("/Users/.forger")
}

pub fn mkdir_p(path: &str) {
    if path.is_empty() {
        return;
    }
    let mut built = String::new();
    if path.starts_with('/') {
        built.push('/');
    }
    for part in path.split('/') {
        if part.is_empty() {
            continue;
        }
        if !built.is_empty() && !built.ends_with('/') {
            built.push('/');
        }
        built.push_str(part);
        let _ = anyos_std::fs::mkdir(&built);
    }
}

pub fn load_world_summaries() -> Vec<WorldSummary> {
    let path = index_path();
    let Ok(text) = anyos_std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(root) = Value::parse(&text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(items) = root["worlds"].as_array() {
        for item in items {
            let id = item["id"].as_str().unwrap_or("");
            let name = item["name"].as_str().unwrap_or("");
            let seed = item["seed"].as_u64().unwrap_or(42) as u32;
            if !id.is_empty() && !name.is_empty() {
                out.push(WorldSummary {
                    id: String::from(id),
                    name: String::from(name),
                    seed,
                    land: land_of(item),
                });
            }
        }
    }
    out
}

fn land_of(v: &Value) -> u8 {
    v["land"].as_u64().unwrap_or(0).min(crate::land::STORY as u64) as u8
}

pub fn fresh_world(seed: u32, land: u8, survival: bool) -> WorldSnapshot {
    let mut inventory = Inventory::new();
    if !survival {
        for id in crate::inventory::MATERIALS {
            for _ in 0..64 {
                inventory.add_block(id);
            }
        }
    }
    WorldSnapshot {
        favours: BTreeMap::new(),
        markets: Default::default(),
        charts: Vec::new(),
        lifts: BTreeMap::new(),
        goals: crate::goals::Goals::default(),
        story: None,
        summary: WorldSummary {
            id: String::new(),
            name: String::from("Panorama"),
            seed,
            land,
        },
        player: PlayerSnapshot {
            new_spawn: true,
            hour: MORNING,
            vitals: crate::survival::Vitals::new(survival),
            x: 0.0,
            y: 80.0,
            z: 0.0,
            yaw: 0.0,
            pitch: 0.22,
            flying: false,
        },
        inventory_counts: inventory.counts_snapshot(),
        inventory_hotbar: inventory.hotbar_snapshot(),
        inventory_selected_slot: 0,
        modifications: BTreeMap::new(),
        trains: Vec::new(),
        home: None,
        guests: Vec::new(),
        weather: None,
        helper: None,
        animals: Vec::new(),
        labs: BTreeMap::new(),
        fires: Vec::new(),
        science: Default::default(),
        boilers: BTreeMap::new(),
        cores: BTreeMap::new(),
        rings: BTreeMap::new(),
        lore: Default::default(),
        shoots: Vec::new(),
    }
}

pub fn create_world(name: &str, seed: u32, survival: bool) -> Option<WorldSummary> {
    let of = crate::land::Origin { seed, land: crate::land::NEWEST };
    let trains = crate::physics::train::Rails::at_the_station(&crate::world::World::with_land(seed, of.land));
    create(name, of, survival, trains, None)
}

pub fn create(name: &str, of: crate::land::Origin, survival: bool, trains: Vec<Train>, story: Option<crate::story::Story>) -> Option<WorldSummary> {
    let trimmed = name.trim();
    let display_name = if trimmed.is_empty() {
        anyos_std::i18n::t("New world")
    } else {
        trimmed
    };
    mkdir_p(&worlds_root());

    let existing = load_world_summaries();
    let id = unique_world_id(display_name, &existing);
    let summary = WorldSummary {
        id,
        name: String::from(display_name),
        seed: of.seed,
        land: of.land,
    };

    let mut snapshot = fresh_world(of.seed, of.land, survival);
    snapshot.summary = summary.clone();
    snapshot.trains = trains;
    snapshot.story = story;

    if !save_world_snapshot(&snapshot) {
        return None;
    }

    let mut updated = existing;
    updated.insert(0, summary.clone());
    save_world_index(&updated);
    Some(summary)
}

/// Delete a world with all that belongs to it. False if something is left;
/// the world stays in the list then and it can be tried again.
pub fn delete_world(id: &str) -> bool {
    let mut list = load_world_summaries();
    let Some(at) = list.iter().position(|w| w.id == id) else { return false };
    // Only files the game has made, whatever else lies there.
    let folder = world_dir_path(id);
    let mut files: Vec<String> = ["names.txt", "host.conf"].iter().map(|name| format!("{}/{}", folder, name)).collect();
    files.extend((1..FORMAT).map(|format| original_path(id, format)));
    // The last one, so the world can be played as long as it is there.
    files.push(world_file_path(id));
    for file in files {
        // Beside it is what an interrupted attempt to write left behind.
        if !crate::files::remove(&format!("{}.new", file)) || !crate::files::remove(&file) {
            anyos_std::println!("forger: could not delete {}", file);
            return false;
        }
    }
    // It stays if the player has put something into it.
    crate::files::remove(&folder);
    list.remove(at);
    save_world_index(&list)
}

/// Counts up when an older game could not read all of a world. Since 2 there
/// are blocks beyond 255.
const FORMAT: u32 = 2;

pub(crate) fn original_path(id: &str, format: u32) -> String {
    format!("{}/world.format{}.json", world_dir_path(id), format)
}

/// Keep a world as an older game wrote it, once, before it is written anew.
fn keep_original(id: &str, format: u32, text: &str) {
    let path = original_path(id, format);
    if anyos_std::fs::read_to_string(&path).is_err() && anyos_std::fs::write_bytes(&path, text.as_bytes()).is_err() {
        anyos_std::println!("forger: no copy of the old world {}", id);
    }
}

/// None, and the file stays as it is, if it is damaged or from a newer game.
pub fn load_world(id: &str) -> Option<WorldSnapshot> {
    let Ok(text) = anyos_std::fs::read_to_string(&world_file_path(id)) else {
        return None;
    };
    let Ok(root) = Value::parse(&text) else {
        return None;
    };
    match root["format"].as_u64().unwrap_or(1) as u32 {
        FORMAT => {}
        old if old < FORMAT => keep_original(id, old, &text),
        _ => return None,
    }

    let name = root["name"].as_str().unwrap_or(id);
    let seed = root["seed"].as_u64().unwrap_or(42) as u32;
    // Existing worlds retain their flight permission and inventory.
    let mut vitals =
        crate::survival::Vitals::new(root["player"]["survival"].as_bool().unwrap_or(false));
    vitals.health = (root["player"]["health"].as_f64().unwrap_or(100.0) as f32).clamp(1.0, 100.0);
    let (lungs, bottle) = (crate::diving::LUNGS, crate::diving::BOTTLE);
    vitals.breath = crate::diving::Breath {
        air: (root["player"]["air"].as_f64().unwrap_or(lungs as f64) as f32).clamp(0.0, lungs),
        bottle: (root["player"]["bottle"].as_f64().unwrap_or(bottle as f64) as f32).clamp(0.0, bottle),
        worn: root["player"]["gear"].as_bool().unwrap_or(false),
    };
    vitals.suit = root["player"]["suit"].as_bool().unwrap_or(false);
    vitals.armour = root["player"]["armour"].as_bool().unwrap_or(false);
    vitals.rescues = root["player"]["rescues"].as_u64().unwrap_or(0) as u32;
    let player = PlayerSnapshot {
        new_spawn: root["player"]["new_spawn"].as_bool().unwrap_or(false),
        hour: root["player"]["hour"].as_f64().map_or(MORNING, |h| (h as f32).clamp(0.0, 23.99)),
        vitals,
        x: root["player"]["x"].as_f64().unwrap_or(0.0) as f32,
        y: root["player"]["y"].as_f64().unwrap_or(80.0) as f32,
        z: root["player"]["z"].as_f64().unwrap_or(0.0) as f32,
        yaw: root["player"]["yaw"].as_f64().unwrap_or(0.0) as f32,
        pitch: root["player"]["pitch"].as_f64().unwrap_or(0.0) as f32,
        flying: root["player"]["flying"].as_bool().unwrap_or(false),
    };

    let mut inventory_counts = [0u16; block::KINDS];
    if let Some(arr) = root["inventory"]["counts"].as_array() {
        for (i, value) in arr.iter().enumerate().take(block::KINDS) {
            inventory_counts[i] = value.as_u64().unwrap_or(0).min(u16::MAX as u64) as u16;
        }
    }

    let mut inventory_hotbar = [block::AIR; HOTBAR_SLOTS];
    if let Some(arr) = root["inventory"]["hotbar"].as_array() {
        for (i, value) in arr.iter().enumerate().take(HOTBAR_SLOTS) {
            inventory_hotbar[i] = value
                .as_u64()
                .and_then(collectible)
                .unwrap_or(block::AIR);
        }
    }

    let mut modifications = BTreeMap::new();
    if let Some(arr) = root["modifications"].as_array() {
        for item in arr {
            let x = item["x"].as_i64().unwrap_or(0) as i32;
            let y = item["y"].as_i64().unwrap_or(0) as i32;
            let z = item["z"].as_i64().unwrap_or(0) as i32;
            let Some(id) = item["id"]
                .as_u64()
                .filter(|&v| v < block::BLOCK_COUNT as u64)
            else {
                continue;
            };
            let id = id as block::Id;
            modifications.insert((x, y, z), id);
        }
    }

    unpack(root["blocks"].as_str().unwrap_or(""), &mut modifications);

    let mut guests = Vec::new();
    for item in root["guests"].as_array().into_iter().flatten() {
        let mut counts = [0u16; block::KINDS];
        for (n, value) in counts.iter_mut().zip(item["counts"].as_array().into_iter().flatten()) {
            *n = value.as_u64().unwrap_or(0).min(u16::MAX as u64) as u16;
        }
        guests.push(Absent { name: String::from(item["name"].as_str().unwrap_or("")), pos: place(item), counts, home: read_home(&item["home"]) });
    }
    let helper = &root["helper"];
    let helper = helper["order"].as_u64().and_then(|n| Order::from_u8(n as u8)).map(|order| HelperSnapshot {
        pos: place(helper),
        order,
        load: helper["load"]
            .as_u64()
            .and_then(collectible)
            .map(|id| (id, helper["count"].as_u64().unwrap_or(0).min(999) as u16)),
    });

    let sky = &root["weather"];
    let part = |k: &str| sky[k].as_f64().unwrap_or(0.0) as f32;
    let weather = sky["kind"]
        .as_u64()
        .and_then(|n| Kind::from_u8(n.min(255) as u8))
        .map(|kind| WeatherSnapshot { season: part("season"), kind, wet: part("wet"), snow: part("snow"), stage: part("stage") });

    let mut favours = BTreeMap::new();
    for item in root["favours"].as_array().into_iter().flatten() {
        let [x, y, z] = ["x", "y", "z"].map(|k| item[k].as_i64().unwrap_or(0) as i32);
        favours.insert(([x, y, z], item["house"].as_u64().unwrap_or(0) as u8), item["count"].as_u64().unwrap_or(0).min(9999) as u16);
    }

    Some(WorldSnapshot {
        lore: lore::read(&root["lore"]),
        markets: market::read(&root["markets"]),
        charts: charts::read(&root["charts"]),
        science: science::read(&root["science"]),
        boilers: science::read_boilers(&root["boilers"]),
        cores: science::read_cores(&root["cores"]),
        rings: science::read_rings(&root["rings"]),
        lifts: machines::read(&root["lifts"]),
        guests,
        helper,
        fires: fires::read(&root["fires"]),
        labs: root["labs"].as_array().into_iter().flatten().filter_map(flask).take(256).collect(),
        shoots: root["shoots"].as_array().into_iter().flatten().filter_map(shoot).take(256).collect(),
        animals: root["animals"].as_array().into_iter().flatten().filter_map(animal).take(256).collect(),
        story: story::read(&root["story"]),
        goals: crate::goals::Goals {
            done: root["goals"]["done"].as_u64().unwrap_or(0) as u32,
            favours: root["goals"]["favours"].as_u64().unwrap_or(0).min(9999) as u16,
            places: root["goals"]["places"].as_u64().unwrap_or(0).min(9999) as u16,
        },
        favours,
        weather,
        summary: WorldSummary {
            id: String::from(id),
            name: String::from(name),
            seed,
            land: land_of(&root),
        },
        player,
        inventory_counts,
        inventory_hotbar,
        inventory_selected_slot: root["inventory"]["selected_slot"]
            .as_u64()
            .unwrap_or(0)
            .min((HOTBAR_SLOTS - 1) as u64) as usize,
        modifications,
        trains: read_trains(&root["trains"]),
        home: read_home(&root["home"]),
    })
}

pub fn save_world_snapshot(snapshot: &WorldSnapshot) -> bool {
    let world_dir = world_dir_path(&snapshot.summary.id);
    mkdir_p(&world_dir);

    let mut root = Value::new_object();
    root.set("format", FORMAT.into());
    root.set("id", snapshot.summary.id.clone().into());
    root.set("name", snapshot.summary.name.clone().into());
    root.set("seed", snapshot.summary.seed.into());
    root.set("land", (snapshot.summary.land as u32).into());

    let mut player = Value::new_object();
    player.set("x", (snapshot.player.x as f64).into());
    player.set("y", (snapshot.player.y as f64).into());
    player.set("z", (snapshot.player.z as f64).into());
    player.set("yaw", (snapshot.player.yaw as f64).into());
    player.set("pitch", (snapshot.player.pitch as f64).into());
    player.set("flying", snapshot.player.flying.into());
    player.set("new_spawn", snapshot.player.new_spawn.into());
    player.set("hour", (snapshot.player.hour as f64).into());
    player.set("survival", snapshot.player.vitals.survival.into());
    player.set("health", (snapshot.player.vitals.health as f64).into());
    player.set("air", (snapshot.player.vitals.breath.air as f64).into());
    player.set("bottle", (snapshot.player.vitals.breath.bottle as f64).into());
    player.set("gear", snapshot.player.vitals.breath.worn.into());
    player.set("suit", snapshot.player.vitals.suit.into());
    player.set("armour", snapshot.player.vitals.armour.into());
    player.set("rescues", snapshot.player.vitals.rescues.into());
    root.set("player", player);
    if let Some(w) = snapshot.weather {
        let mut sky = Value::new_object();
        sky.set("season", (w.season as f64).into());
        sky.set("kind", (w.kind as u32).into());
        sky.set("wet", (w.wet as f64).into());
        sky.set("snow", (w.snow as f64).into());
        sky.set("stage", (w.stage as f64).into());
        root.set("weather", sky);
    }

    let mut inventory = Value::new_object();
    let mut counts = Value::new_array();
    for count in snapshot.inventory_counts {
        counts.push((count as u32).into());
    }
    let mut hotbar = Value::new_array();
    for block_id in snapshot.inventory_hotbar {
        hotbar.push((block_id as u32).into());
    }
    inventory.set("counts", counts);
    inventory.set("hotbar", hotbar);
    inventory.set(
        "selected_slot",
        (snapshot.inventory_selected_slot as u32).into(),
    );
    root.set("inventory", inventory);

    root.set("blocks", pack(&snapshot.modifications).into());

    if let Some(home) = snapshot.home {
        root.set("home", write_home(home));
    }
    root.set("trains", write_trains(&snapshot.trains));

    let mut guests = Value::new_array();
    for guest in &snapshot.guests {
        let mut item = Value::new_object();
        item.set("name", guest.name.clone().into());
        set_place(&mut item, guest.pos);
        let mut counts = Value::new_array();
        for count in guest.counts {
            counts.push((count as u32).into());
        }
        item.set("counts", counts);
        if let Some(home) = guest.home {
            item.set("home", write_home(home));
        }
        guests.push(item);
    }
    root.set("guests", guests);
    if let Some(helper) = snapshot.helper {
        let mut item = Value::new_object();
        set_place(&mut item, helper.pos);
        item.set("order", (helper.order as u32).into());
        if let Some((id, count)) = helper.load {
            item.set("load", (id as u32).into());
            item.set("count", (count as u32).into());
        }
        root.set("helper", item);
    }

    root.set("lore", lore::write(&snapshot.lore));
    root.set("charts", charts::write(&snapshot.charts));
    root.set("science", science::write(&snapshot.science));
    root.set("boilers", science::write_boilers(&snapshot.boilers));
    root.set("cores", science::write_cores(&snapshot.cores));
    root.set("rings", science::write_rings(&snapshot.rings));
    root.set("lifts", machines::write(&snapshot.lifts));
    root.set("markets", market::write(&snapshot.markets));
    let mut animals = Value::new_array();
    snapshot.animals.iter().for_each(|a| animals.push(set_animal(a)));
    root.set("animals", animals);
    root.set("fires", fires::write(&snapshot.fires));
    let mut labs = Value::new_array();
    snapshot.labs.iter().for_each(|(at, v)| labs.push(set_flask(*at, v)));
    root.set("labs", labs);
    let mut shoots = Value::new_array();
    snapshot.shoots.iter().for_each(|s| shoots.push(set_shoot(s)));
    root.set("shoots", shoots);

    let mut favours = Value::new_array();
    for (&([x, y, z], house), &count) in &snapshot.favours {
        let mut item = Value::new_object();
        for (k, n) in [("x", x), ("y", y), ("z", z), ("house", house as i32), ("count", count as i32)] {
            item.set(k, (n as i64).into());
        }
        favours.push(item);
    }
    root.set("favours", favours);
    let mut goals = Value::new_object();
    goals.set("done", snapshot.goals.done.into());
    goals.set("favours", (snapshot.goals.favours as u32).into());
    goals.set("places", (snapshot.goals.places as u32).into());
    root.set("goals", goals);
    if let Some(s) = &snapshot.story {
        root.set("story", story::write(s));
    }

    crate::files::replace(&world_file_path(&snapshot.summary.id), root.to_json_string_pretty().as_bytes(), false)
}

/// The bed somebody comes back to.
fn write_home(home: [i32; 3]) -> Value {
    let mut place = Value::new_object();
    for (k, v) in ["x", "y", "z"].iter().zip(home) {
        place.set(k, (v as i64).into());
    }
    place
}

fn read_home(value: &Value) -> Option<[i32; 3]> {
    value.as_object().map(|_| ["x", "y", "z"].map(|k| value[k].as_i64().unwrap_or(0) as i32))
}

fn write_trains(trains: &[Train]) -> Value {
    let mut all = Value::new_array();
    for train in trains {
        let mut cars = Value::new_array();
        for car in &train.cars {
            let mut item = Value::new_object();
            for (k, n) in [("kind", car.kind as u32), ("coal", car.coal as u32), ("goods", car.load.0 as u32), ("count", car.load.1 as u32)] {
                item.set(k, n.into());
            }
            for (k, n) in [("fire", car.fire), ("water", car.water), ("steam", car.steam)] {
                item.set(k, (n as f64).into());
            }
            item.set("turned", car.turned.into());
            for (k, spot) in [("front", car.front), ("rear", car.rear)] {
                let mut at = Value::new_object();
                for (k, n) in [("x", spot.cell[0]), ("y", spot.cell[1]), ("z", spot.cell[2]), ("shape", spot.shape as i32), ("from", spot.from as i32)] {
                    at.set(k, (n as i64).into());
                }
                at.set("way", (spot.way as f64).into());
                item.set(k, at);
            }
            cars.push(item);
        }
        all.push(cars);
    }
    all
}

fn read_trains(all: &Value) -> Vec<Train> {
    let mut number = 1 << 30;
    let mut trains = Vec::new();
    for list in all.as_array().into_iter().flatten() {
        let mut train = Train::default();
        for item in list.as_array().into_iter().flatten() {
            let whole = |k: &str| item[k].as_u64().unwrap_or(0).min(u16::MAX as u64) as u16;
            let part = |k: &str| item[k].as_f64().unwrap_or(0.0) as f32;
            let spot = |k: &str| {
                let at = &item[k];
                let n = |k: &str| at[k].as_i64().unwrap_or(0) as i32;
                Spot {
                    cell: [n("x"), n("y"), n("z")],
                    shape: n("shape").clamp(0, block::RAIL_SHAPES as i32 - 1) as u8,
                    from: n("from").clamp(0, 1) as usize,
                    way: (at["way"].as_f64().unwrap_or(0.0) as f32).clamp(0.0, 1.4),
                }
            };
            let kind: block::Id = whole("kind");
            if !block::is_vehicle(kind) {
                continue;
            }
            number += 1;
            let mut car = Car::new(number, kind, spot("front"), spot("rear"));
            car.turned = item["turned"].as_bool().unwrap_or(false);
            car.coal = whole("coal");
            (car.fire, car.water, car.steam) = (part("fire").clamp(0.0, 60.0), part("water").clamp(0.0, 1.0), part("steam").clamp(0.0, 1.0));
            if let Some(goods) = item["goods"].as_u64().and_then(collectible) {
                car.load = (goods, whole("count"));
            }
            train.cars.push(car);
        }
        if !train.cars.is_empty() {
            trains.push(train);
        }
    }
    trains
}

fn save_world_index(items: &[WorldSummary]) -> bool {
    mkdir_p(&worlds_root());
    let mut root = Value::new_object();
    let mut worlds = Value::new_array();
    for summary in items {
        let mut item = Value::new_object();
        item.set("id", summary.id.clone().into());
        item.set("name", summary.name.clone().into());
        item.set("seed", summary.seed.into());
        item.set("land", (summary.land as u32).into());
        worlds.push(item);
    }
    root.set("worlds", worlds);
    crate::files::replace(&index_path(), root.to_json_string_pretty().as_bytes(), false)
}

fn worlds_root() -> String {
    format!("{}/worlds", data_root())
}

fn index_path() -> String {
    format!("{}/index.json", worlds_root())
}

fn world_dir_path(id: &str) -> String {
    format!("{}/{}", worlds_root(), id)
}

pub(crate) fn world_file_path(id: &str) -> String {
    format!("{}/world.json", world_dir_path(id))
}

fn unique_world_id(name: &str, existing: &[WorldSummary]) -> String {
    let mut base = slugify(name);
    if base.is_empty() {
        base = String::from("welt");
    }
    let mut candidate = base.clone();
    let mut suffix = 2u32;
    while existing.iter().any(|item| item.id == candidate) {
        candidate = format!("{}-{}", base, suffix);
        suffix += 1;
    }
    candidate
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in name.chars() {
        let mapped = if ch.is_ascii_alphanumeric() {
            ch.to_ascii_lowercase()
        } else if ch == ' ' || ch == '-' || ch == '_' {
            '-'
        } else {
            continue;
        };
        if mapped == '-' {
            if last_dash || out.is_empty() {
                continue;
            }
            last_dash = true;
        } else {
            last_dash = false;
        }
        out.push(mapped);
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}
