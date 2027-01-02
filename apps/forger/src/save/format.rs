//! JSON for the world list and individual worlds. This layer translates
//! legacy data and rejects newer versions without touching the filesystem.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::json::Value;
use libforger::snapshot::{
    pack_blocks, unpack_blocks, Animal, HelperSnapshot, PlayerSnapshot, WeatherSnapshot,
    WorldSnapshot, WorldSummary, MORNING,
};

use super::{charts, fires, lore, machines, market, science, story};
use crate::inventory::HOTBAR_SLOTS;
use crate::life::family::Genes;
use crate::plants::trees::Shoot;
use crate::block;
use crate::lab::{Stuff, Vessel};
use crate::weather::Kind;
use crate::life::farm::{Farm, Tie};
use crate::life::spider::{Nature, MOST};
use crate::life::{Creature, Order, Species};
use crate::math::V3;
use crate::physics::rail::Spot;
use crate::physics::train::{Car, Train};
use crate::net::server::Absent;

/// Counts up when an older game could not read all of a world. Since 2 there
/// are blocks beyond 255, since 3 every world has its lake and what belongs to it.
pub(super) const FORMAT: u32 = 3;

pub(super) fn read_index(text: &str) -> Vec<WorldSummary> {
    let Ok(root) = Value::parse(text) else {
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
    crate::land::known(v["land"].as_u64().unwrap_or(0))
}

/// The place of the lake, if it can be one.
fn lake_of(v: &Value) -> Option<[i32; 3]> {
    let n = |i: usize| v.as_array()?.get(i)?.as_i64();
    let border = crate::net::protocol::BORDER as i64;
    let inside = |n: &i64| n.abs() < border;
    let (x, z) = (n(0).filter(inside)?, n(2).filter(inside)?);
    Some([x as i32, crate::world::SEA_LEVEL + 1, z as i32])
}

/// Rows of chunks.
fn rows_of(v: &Value) -> Option<Vec<[i32; 3]>> {
    v.as_array().map(|_| lore::numbers(v).chunks_exact(3).map(|r| [r[0], r[1], r[2]].map(|n| n as i32)).collect())
}

pub(super) fn write_index(items: &[WorldSummary]) -> String {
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
    root.to_json_string_pretty()
}

fn animal(v: &Value) -> Option<Animal> {
    let part = |k: &str| v[k].as_f64().unwrap_or(0.0).clamp(0.0, 1000.0) as f32;
    let species = Species::from_u8(v["species"].as_u64()?.min(255) as u8).filter(|s| s.is_animal() && !s.is_desert())?;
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

/// Something to own, if a number of a save is one.
fn collectible(n: u64) -> Option<block::Id> {
    block::Id::try_from(n).ok().filter(|&id| block::is_collectible(id))
}

/// Return the source version so the caller can keep a copy before upgrading.
pub(super) fn read_world(id: &str, text: &str) -> Option<(u32, WorldSnapshot)> {
    let root = Value::parse(text).ok()?;
    // Only worlds without a version field default to the legacy format.
    // Compare before converting so a future or fractional version cannot be truncated.
    let version = match root.as_object()?.get("format") {
        None => 1,
        Some(value) => {
            let number = value.as_f64()?;
            (1..=FORMAT).find(|&v| f64::from(v) == number)?
        }
    };

    let name = root["name"].as_str().unwrap_or(id);
    let seed = root["seed"].as_u64().unwrap_or(42) as u32;
    // Existing worlds retain their flight permission and inventory.
    let mut vitals =
        crate::survival::Vitals::new(root["player"]["survival"].as_bool().unwrap_or(false));
    vitals.health = (root["player"]["health"].as_f64().unwrap_or(100.0) as f32).clamp(1.0, 100.0);
    vitals.recovering = root["player"]["recovering"].as_f64().unwrap_or(0.0).clamp(0.0, 12.0) as f32;
    let (lungs, bottle) = (crate::diving::LUNGS, crate::diving::BOTTLE);
    vitals.breath = crate::diving::Breath {
        air: (root["player"]["air"].as_f64().unwrap_or(lungs as f64) as f32).clamp(0.0, lungs),
        bottle: (root["player"]["bottle"].as_f64().unwrap_or(bottle as f64) as f32).clamp(0.0, bottle),
        worn: root["player"]["gear"].as_bool().unwrap_or(false),
    };
    vitals.suit = root["player"]["suit"].as_bool().unwrap_or(false);
    vitals.armour = root["player"]["armour"].as_bool().unwrap_or(false);
    // The name is from the time when nobody was told of a death.
    vitals.deaths = root["player"]["rescues"].as_u64().unwrap_or(0) as u32;
    vitals.dead = root["player"]["dead"].as_u64().and_then(|n| crate::survival::Cause::from_u8(n.min(255) as u8));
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
        rested: root["player"]["rested"].as_bool().unwrap_or(false),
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

    unpack_blocks(root["blocks"].as_str().unwrap_or(""), &mut modifications);

    let mut guests = Vec::new();
    for item in root["guests"].as_array().into_iter().flatten() {
        let mut counts = [0u16; block::KINDS];
        for (n, value) in counts.iter_mut().zip(item["counts"].as_array().into_iter().flatten()) {
            *n = value.as_u64().unwrap_or(0).min(u16::MAX as u64) as u16;
        }
        guests.push(Absent { name: String::from(item["name"].as_str().unwrap_or("")), pos: place(item), counts, home: read_home(&item["home"]), deaths: item["deaths"].as_u64().unwrap_or(0) as u32, dead: item["dead"].as_bool().unwrap_or(false) });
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

    let snapshot = WorldSnapshot {
        lake: lake_of(&root["lake"]),
        kept: rows_of(&root["kept"]),
        trodden: rows_of(&root["trodden"]),
        cities: rows_of(&root["cities"]),
        lore: lore::read(&root["lore"]),
        markets: market::read(&root["markets"]),
        charts: charts::read(&root["charts"]),
        science: science::read(&root["science"]),
        boilers: science::read_boilers(&root["boilers"]),
        cores: science::read_cores(&root["cores"]),
        rings: science::read_rings(&root["rings"]),
        rain: lore::numbers(&root["rain"]).chunks_exact(4).filter_map(|row| {
            let [x, y, z] = [row[0] as i32, row[1] as i32, row[2] as i32];
            let amount = row[3] as f32;
            let id = *modifications.get(&(x, y, z))?;
            ((1..crate::world::CHUNK_Y as i32).contains(&y)
                && x.unsigned_abs() < i32::MAX as u32 && z.unsigned_abs() < i32::MAX as u32
                && (0.0..=1.0).contains(&amount)
                && (id == block::AIR || id == block::WATER && amount > 0.0))
                .then_some(([x, y, z], amount))
        }).collect(),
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
    };
    Some((version, snapshot))
}

pub(super) fn write_world(snapshot: &WorldSnapshot) -> String {
    let mut root = Value::new_object();
    root.set("format", FORMAT.into());
    root.set("id", snapshot.summary.id.clone().into());
    root.set("name", snapshot.summary.name.clone().into());
    root.set("seed", snapshot.summary.seed.into());
    root.set("land", (snapshot.summary.land as u32).into());
    if let Some(at) = snapshot.lake {
        let mut place = Value::new_array();
        at.into_iter().for_each(|n| place.push((n as i64).into()));
        root.set("lake", place);
    }

    for (name, rows) in [("kept", &snapshot.kept), ("trodden", &snapshot.trodden), ("cities", &snapshot.cities)] {
        let Some(rows) = rows else { continue };
        let mut all = Value::new_array();
        rows.iter().flatten().for_each(|n| all.push((*n as i64).into()));
        root.set(name, all);
    }

    let mut player = Value::new_object();
    player.set("x", (snapshot.player.x as f64).into());
    player.set("y", (snapshot.player.y as f64).into());
    player.set("z", (snapshot.player.z as f64).into());
    player.set("yaw", (snapshot.player.yaw as f64).into());
    player.set("pitch", (snapshot.player.pitch as f64).into());
    player.set("flying", snapshot.player.flying.into());
    player.set("rested", snapshot.player.rested.into());
    player.set("new_spawn", snapshot.player.new_spawn.into());
    player.set("hour", (snapshot.player.hour as f64).into());
    player.set("survival", snapshot.player.vitals.survival.into());
    player.set("health", (snapshot.player.vitals.health as f64).into());
    if snapshot.player.vitals.recovering > 0.0 {
        player.set("recovering", (snapshot.player.vitals.recovering as f64).into());
    }
    player.set("air", (snapshot.player.vitals.breath.air as f64).into());
    player.set("bottle", (snapshot.player.vitals.breath.bottle as f64).into());
    player.set("gear", snapshot.player.vitals.breath.worn.into());
    player.set("suit", snapshot.player.vitals.suit.into());
    player.set("armour", snapshot.player.vitals.armour.into());
    player.set("rescues", snapshot.player.vitals.deaths.into());
    if let Some(cause) = snapshot.player.vitals.dead {
        player.set("dead", (cause as u32).into());
    }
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

    root.set("blocks", pack_blocks(&snapshot.modifications).into());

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
        item.set("deaths", guest.deaths.into());
        item.set("dead", guest.dead.into());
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
    if !snapshot.rain.is_empty() {
        root.set("rain", lore::list(snapshot.rain.iter().flat_map(|(&[x, y, z], &level)| {
            [x as f64, y as f64, z as f64, level as f64]
        })));
    }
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

    root.to_json_string_pretty()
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
