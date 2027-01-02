//! The part of a world kept between games. The client and server take the
//! same snapshot of a simulation, independently of JSON and file storage.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::block;
use crate::inventory::{Inventory, HOTBAR_SLOTS};
use crate::lab::Vessel;
use crate::life::farm::Farm;
use crate::life::spider::Nature;
use crate::life::village::Address;
use crate::life::{Order, Species};
use crate::math::V3;
use crate::net::server::Absent;
use crate::physics::train::Train;
use crate::plants::trees::Shoot;
use crate::tokamak::{Ring, Wish};
use crate::weather::Kind;

#[path = "snapshot/keep.rs"]
mod keep;

pub type Rings = BTreeMap<[i32; 3], (Ring, Wish)>;

#[derive(Clone)]
pub struct WorldSummary {
    pub id: String,
    pub name: String,
    pub seed: u32,
    /// How the land is made, 0 in saves of the first versions.
    pub land: u8,
}

/// Hour a world begins at, and one from a save without it.
pub const MORNING: f32 = 8.5;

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
    /// Whether they have sat at the still lake before.
    pub rested: bool,
}

#[derive(Clone)]
pub struct WorldSnapshot {
    pub summary: WorldSummary,
    /// Where the still lake is, unknown in saves of older games.
    pub lake: Option<[i32; 3]>,
    /// Chunks that stay as they were, unknown in saves of older games.
    pub kept: Option<crate::land::kept::Rows>,
    /// The same for places without new flowers.
    pub trodden: Option<crate::land::kept::Rows>,
    /// What has become of its cities, `None` in worlds without any.
    pub cities: Option<crate::land::city::Rows>,
    pub player: PlayerSnapshot,
    pub inventory_counts: [u16; block::KINDS],
    pub inventory_hotbar: [block::Id; HOTBAR_SLOTS],
    pub inventory_selected_slot: usize,
    pub rain: BTreeMap<[i32; 3], f32>,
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
    pub rings: Rings,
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
        lake: None,
        kept: Some(Vec::new()),
        trodden: Some(Vec::new()),
        cities: (land >= crate::land::cove::SINCE).then(Vec::new),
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
            rested: false,
        },
        inventory_counts: inventory.counts_snapshot(),
        inventory_hotbar: inventory.hotbar_snapshot(),
        inventory_selected_slot: 0,
        rain: BTreeMap::new(),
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

/// Changed blocks as "x,y,z,id;" in one text, quick to write and read.
pub fn pack_blocks(blocks: &BTreeMap<(i32, i32, i32), block::Id>) -> String {
    let mut out = String::with_capacity(blocks.len() * 14);
    for (&(x, y, z), &id) in blocks {
        let _ = write!(out, "{},{},{},{};", x, y, z, id);
    }
    out
}

/// Apply the compact edits after the legacy list of changed blocks.
pub fn unpack_blocks(text: &str, blocks: &mut BTreeMap<(i32, i32, i32), block::Id>) {
    for entry in text.split(';') {
        let mut n = entry.split(',').map(|n| n.parse::<i32>().ok());
        if let (Some(Some(x)), Some(Some(y)), Some(Some(z)), Some(Some(id))) = (n.next(), n.next(), n.next(), n.next()) {
            if block::Id::try_from(id).is_ok_and(block::known) {
                blocks.insert((x, y, z), id as block::Id);
            }
        }
    }
}
