//! Messages between games. A frame is its length in two bytes, a kind and the
//! content, all numbers little endian. Nothing read here is trusted: lengths,
//! numbers and names are checked before anybody sees them.

use alloc::string::String;
use alloc::vec::Vec;

use super::telling::{Board, Cue};
use crate::rest::Night;
use crate::survival::{Cause, Outfit};
use crate::angling::{fish, News as Bite, State};
use crate::archery::{Arrow, Held};
use crate::block;
use crate::lab::{Deed, Stuff, Vessel};
use crate::weather::Kind;
use crate::physics::craft::Refusal;
use crate::physics::train::{Call, Seen, MOST};
use crate::land::hoard::{self, Chart, Found};
use crate::life::market::Trade;
use crate::life::village::{Favour, Speech, NAMES};
use crate::life::family::Genes;
use crate::life::farm::{Farm, Tie, YOUNG};
use crate::life::learn::{skill::Skill, Word};
use crate::life::{Order, Species};
use crate::math::{length, V3};
use crate::physics::Cell;
use crate::reactor::{Core, Plant, Yield};
use crate::research::Research;
use crate::sim::plant::Unit;
use crate::sim::{firebox, steam};
use crate::sim::ring;
use crate::world::ice::{Hole, Strain};
use crate::tokamak::{Event, Ring, Wish};
use crate::tokamak::Yield as Burn;

pub const MAGIC: u32 = 0x4752_4F46; // "FORG"
pub const VERSION: u16 = 48;
/// TCP for the game, UDP to find it in the local network.
pub use super::rules::PORT;
/// Longest frame a guest may send.
pub const GUEST_FRAME: usize = 512;
/// Longest frame a server may send.
pub const SERVER_FRAME: usize = 60_000;
pub const NAME: usize = 20;
pub const CHAT: usize = 120;
/// Cells per message of changes.
pub const EDITS: usize = 2000;
/// Places further out do not exist.
pub const BORDER: f32 = 1.0e6;

#[derive(Clone, Debug, PartialEq)]
pub enum ToServer {
    Hello { name: String },
    Move { pos: V3, yaw: f32, pitch: f32 },
    Break(Cell),
    Place(Cell, block::Id),
    Hit(u32),
    Order { helper: u32, order: Order },
    CallHelper,
    Craft(u8),
    Chat(String),
    /// A command without its slash, see `commands`.
    Command(String),
    /// The player has died, and comes back with `Rescue`.
    Died(Cause),
    /// Back to the starting point after an accident.
    Rescue,
    /// Flip a switch or light a charge.
    Touch(Cell),
    /// Take the wheel at a helm, step on the craft of somebody, get off.
    Board(Cell),
    Join { body: u32, on: Cell },
    Leave,
    /// Forward and to the right.
    Steer([i8; 2]),
    /// Speak to somebody of a village.
    Talk(u32),
    /// Answer a question of the story, end a talk, open a diary.
    Choose(u8),
    Hush,
    Read(Cell),
    /// Use a vehicle on rails with something in the hand, or take it apart.
    Handle { car: u32, with: block::Id },
    Unrail(u32),
    /// Whistle or uncouple.
    Call(Call),
    /// The material in the hand has changed.
    Hand(block::Id),
    /// Look after an animal with what is in the hand.
    Care { animal: u32, with: block::Id },
    /// Tie the animals on the own rope to a fence.
    Moor(Cell),
    /// Throw one of these away, in this direction.
    Toss(block::Id, V3),
    /// Eat or drink one of these.
    Eat(block::Id),
    /// Throw the float of a rod this way.
    Cast(V3),
    /// Turn the reel or let it go.
    Reel(bool),
    /// Draw the bow, and let the arrow go this way or relax.
    Draw,
    Loose(Option<V3>),
    /// Something at a laboratory.
    Work(Cell, Deed),
    /// Changes what is worn.
    Gear(Outfit),
    /// Finish a topic at a desk.
    Study(Cell, u8),
    /// Where the rods of a reactor are to go, in hundredths, at its panel.
    Rods(Cell, u8),
    /// Field, gas and heating of a Tokamak in hundredths, at its panel.
    Ring(Cell, [u8; 3]),
    /// Make a bed the own one, and lie down in it at night. Get up.
    Bed(Cell),
    Rise,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub id: u32,
    pub pos: V3,
    pub yaw: f32,
    pub pitch: f32,
    pub gear: Outfit,
    /// The bed somebody lies in.
    pub bed: Option<Cell>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Beast {
    pub id: u32,
    pub species: Species,
    pub pos: V3,
    pub ahead: V3,
    pub stride: f32,
    pub health: u8,
    pub hurt: bool,
    pub master: u32,
    pub order: Order,
    pub farm: Farm,
    /// What spiders are like, see `Nature::to_u16`.
    pub nature: u16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub key: u32,
    /// Loose block or a thing to pick up.
    pub item: bool,
    pub id: block::Id,
    pub pos: V3,
    /// Two axes of the rotation in parts of 127.
    pub turn: [i8; 6],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    pub id: u32,
    pub moved: V3,
    pub turn: [i8; 6],
}

#[derive(Clone, Debug, PartialEq)]
pub enum ToGuest {
    Welcome { id: u32, seed: u32, land: u8, lake: Option<Cell>, survival: bool, spawn: V3, day_seconds: u32, hour: f32 },
    Refused(String),
    Edits(Vec<(Cell, block::Id)>),
    /// Rows of chunks that stay as an older game made them, before `Welcome`.
    Kept(Vec<[i32; 3]>),
    /// The same for places without new flowers.
    Trodden(Vec<[i32; 3]>),
    /// What has become of cities. All of it once before `Welcome`, then what
    /// is new.
    Cities(Vec<[i32; 3]>),
    /// A dry excavation is still tracked. None removes it.
    Rain(Vec<(Cell, Option<f32>)>),
    Joined { id: u32, name: String },
    Left(u32),
    People(Vec<Look>),
    Beasts(Vec<Beast>),
    Things(Vec<Thing>),
    /// A tree or building breaks off. `tips` is the side a tree falls to.
    Body { id: u32, pivot: V3, tips: Option<V3>, parts: Vec<(Cell, block::Id)> },
    Poses(Vec<Pose>),
    Burst { id: block::Id, pos: V3, count: u8 },
    Supplies([u16; block::KINDS]),
    Strike { damage: f32, from: V3, cause: Cause },
    /// Somebody else has died.
    Died { name: String, cause: Cause },
    /// How often this guest has died here before.
    Deaths(u32),
    Teleport(V3),
    Chat { from: String, text: String },
    /// Time of the day, sent now and then.
    Hour(f32),
    /// Whether this guest lies in bed, and how the shared night goes.
    Night { lies: bool, night: Night },
    Weather { season: f32, kind: Kind, wet: f32, snow: f32, stage: f32 },
    /// Holes in the ice, cracks below people, and how many holes there were.
    Ice { holes: Vec<Hole>, strains: Vec<Strain>, breaks: u32 },
    /// Somebody of a village answers.
    Speech(Speech),
    /// The story as it stands, and something it tells.
    Story(Board),
    Cue(Cue),
    /// What was in a chest, or a place somebody told of.
    Found(Found),
    /// Body and seat of the craft this guest is on, body 0 is none.
    Ride { body: u32, seat: V3 },
    Cannot(Refusal),
    /// Everything on rails nearby.
    Cars(Vec<Car>),
    Fishes(Vec<Swimmer>),
    /// Heights of the platforms of lifts, by their first block.
    Lifts(Vec<(Cell, f32)>),
    /// Person, float and strain of every line in the water.
    Lines(Vec<(u32, V3, State, u8)>),
    /// What happened to the own line.
    Angled(Bite),
    /// The own helper says something.
    Word(Word),
    /// Flasks nearby, and cells under acid.
    Labs { vessels: Vec<(Cell, Vessel)>, acid: Vec<Cell> },
    /// What has been found out in this world.
    Research(Research),
    /// Reactors nearby.
    Plants(Vec<(Cell, Unit)>),
    /// Boilers nearby.
    Boilers(Vec<(Cell, steam::Unit)>),
    /// Tokamaks nearby.
    Rings(Vec<(Cell, ring::Unit)>),
    /// Arrows nearby, and who has drawn a bow how far.
    Arrows { arrows: Vec<Arrow>, draws: Vec<(u32, u8)> },
    /// Cells on fire with the size of the flames, and food on the spits.
    Flames { fire: Vec<(Cell, u8)>, spits: Vec<(Cell, block::Id, u8)> },
    /// Volcanoes that are awake, by a column of theirs, and for how many
    /// seconds.
    Volcanoes(Vec<([i32; 2], f32)>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Swimmer {
    pub id: u32,
    pub kind: fish::Kind,
    pub weight: f32,
    pub pos: V3,
    pub vel: V3,
}

/// A vehicle with its attitude packed. The wheels turn by themselves.
#[derive(Clone, Debug, PartialEq)]
pub struct Car {
    pub turn: [i8; 6],
    pub seen: Seen,
}

/// Writes one frame.
pub(super) struct Out(Vec<u8>);

impl Out {
    fn new(kind: u8) -> Self {
        Out(alloc::vec![0, 0, kind])
    }
    pub(super) fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    pub(super) fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    fn id(&mut self, v: block::Id) -> &mut Self {
        self.u16(v)
    }
    pub(super) fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }
    pub(super) fn f32(&mut self, v: f32) -> &mut Self {
        self.u32(v.to_bits())
    }
    pub(super) fn v3(&mut self, v: V3) -> &mut Self {
        self.f32(v[0]).f32(v[1]).f32(v[2])
    }
    fn cell(&mut self, c: Cell) -> &mut Self {
        self.u32(c[0] as u32).u16(c[1] as u16).u32(c[2] as u32)
    }
    fn turn(&mut self, t: [i8; 6]) -> &mut Self {
        self.0.extend(t.map(|v| v as u8));
        self
    }
    pub(super) fn text(&mut self, s: &str, limit: usize) -> &mut Self {
        let s = clip(s, limit);
        self.u8(s.len() as u8);
        self.0.extend_from_slice(s.as_bytes());
        self
    }
    fn done(&mut self) -> Vec<u8> {
        let mut out = core::mem::take(&mut self.0);
        let len = (out.len() - 2) as u16;
        out[..2].copy_from_slice(&len.to_le_bytes());
        out
    }
}

/// The start of a text, cut between characters.
pub fn clip(s: &str, limit: usize) -> &str {
    let mut end = s.len().min(limit);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Reads one frame. Every step fails at the end of the data.
pub(super) struct In<'a>(&'a [u8]);

impl In<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*head)
    }
    pub(super) fn u8(&mut self) -> Option<u8> {
        self.take::<1>().map(|b| b[0])
    }
    pub(super) fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }
    pub(super) fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    pub(super) fn f32(&mut self) -> Option<f32> {
        self.u32().map(f32::from_bits).filter(|v| v.is_finite())
    }
    /// A place in the world.
    pub(super) fn place(&mut self) -> Option<V3> {
        let v = [self.f32()?, self.f32()?, self.f32()?];
        v.iter().all(|c| c.abs() < BORDER).then_some(v)
    }
    fn cell(&mut self) -> Option<Cell> {
        let c = [self.u32()? as i32, self.u16()? as i32, self.u32()? as i32];
        let inside = c[0].unsigned_abs() < BORDER as u32 && c[2].unsigned_abs() < BORDER as u32;
        (inside && (0..256).contains(&c[1])).then_some(c)
    }
    fn id(&mut self) -> Option<block::Id> {
        self.u16()
    }
    fn block(&mut self) -> Option<block::Id> {
        self.id().filter(|&id| block::known(id))
    }
    /// Something in a hand or lying around, also what never stands in a cell.
    fn held(&mut self) -> Option<block::Id> {
        self.id().filter(|&id| block::known(id) || block::is_collectible(id))
    }
    /// How an animal is kept.
    fn farm(&mut self) -> Option<Farm> {
        let (flags, genes, young) = (self.u8()?, Genes::from_u8(self.u8()?)?, self.u8()?);
        let tie = match flags >> 3 & 3 {
            0 => Tie::Free,
            1 => Tie::Hand(self.u32()?),
            2 => Tie::Post(self.cell()?),
            _ => return None,
        };
        if flags > 127 {
            return None;
        }
        let has = |bit: u8| flags & bit != 0;
        Some(Farm {
            kept: has(1),
            wares: if has(2) { 0.0 } else { 1.0 },
            lying: has(4),
            alert: has(32),
            young: young as f32 / 255.0 * YOUNG,
            // The host decides whether it is hungry.
            full: 0.0,
            tie,
            genes,
            carries: if has(64) { 1.0 } else { 0.0 },
            ..Farm::default()
        })
    }
    fn flag(&mut self) -> Option<bool> {
        self.u8().filter(|v| *v < 2).map(|v| v == 1)
    }
    fn turn(&mut self) -> Option<[i8; 6]> {
        self.take::<6>().map(|t| t.map(|v| v as i8))
    }
    pub(super) fn text(&mut self, limit: usize) -> Option<String> {
        let len = self.u8()? as usize;
        if len > limit || len > self.0.len() {
            return None;
        }
        let (head, rest) = self.0.split_at(len);
        self.0 = rest;
        let text = core::str::from_utf8(head).ok()?;
        (!text.chars().any(char::is_control)).then(|| String::from(text))
    }
    /// A list with its length in front. `size` is the smallest entry, so a
    /// false length cannot reserve memory.
    fn list<T>(&mut self, size: usize, mut read: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let count = self.u16()? as usize;
        if count * size > self.0.len() {
            return None;
        }
        (0..count).map(|_| read(self)).collect()
    }
}

impl ToServer {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Hello { name } => Out::new(1).u32(MAGIC).u16(VERSION).text(name, NAME).done(),
            Self::Move { pos, yaw, pitch } => Out::new(2).v3(*pos).f32(*yaw).f32(*pitch).done(),
            Self::Break(c) => Out::new(3).cell(*c).done(),
            Self::Place(c, id) => Out::new(4).cell(*c).id(*id).done(),
            Self::Hit(id) => Out::new(5).u32(*id).done(),
            Self::Order { helper, order } => Out::new(6).u32(*helper).u8(*order as u8).done(),
            Self::CallHelper => Out::new(7).done(),
            Self::Craft(n) => Out::new(8).u8(*n).done(),
            Self::Chat(text) => Out::new(9).text(text, CHAT).done(),
            Self::Command(text) => Out::new(41).text(text, CHAT).done(),
            Self::Rescue => Out::new(10).done(),
            Self::Died(cause) => Out::new(42).u8(*cause as u8).done(),
            Self::Touch(c) => Out::new(11).cell(*c).done(),
            Self::Talk(id) => Out::new(12).u32(*id).done(),
            Self::Board(c) => Out::new(13).cell(*c).done(),
            Self::Join { body, on } => Out::new(14).u32(*body).cell(*on).done(),
            Self::Leave => Out::new(15).done(),
            Self::Steer([a, b]) => Out::new(16).u8((a + 1) as u8).u8((b + 1) as u8).done(),
            Self::Handle { car, with } => Out::new(17).u32(*car).id(*with).done(),
            Self::Unrail(car) => Out::new(18).u32(*car).done(),
            Self::Call(call) => Out::new(19).u8(*call as u8).done(),
            Self::Hand(id) => Out::new(20).id(*id).done(),
            Self::Care { animal, with } => Out::new(21).u32(*animal).id(*with).done(),
            Self::Moor(c) => Out::new(22).cell(*c).done(),
            Self::Eat(id) => Out::new(23).id(*id).done(),
            Self::Cast(look) => Out::new(24).v3(*look).done(),
            Self::Reel(on) => Out::new(25).u8(*on as u8).done(),
            Self::Draw => Out::new(26).done(),
            Self::Toss(id, look) => Out::new(33).id(*id).v3(*look).done(),
            Self::Bed(c) => Out::new(36).cell(*c).done(),
            Self::Rise => Out::new(37).done(),
            Self::Choose(way) => Out::new(38).u8(*way).done(),
            Self::Hush => Out::new(39).done(),
            Self::Read(c) => Out::new(40).cell(*c).done(),
            Self::Study(c, topic) => Out::new(30).cell(*c).u8(*topic).done(),
            Self::Rods(c, wish) => Out::new(31).cell(*c).u8(*wish).done(),
            Self::Ring(c, [field, gas, heating]) => Out::new(32).cell(*c).u8(*field).u8(*gas).u8(*heating).done(),
            Self::Gear(on) => Out::new(29).u8(*on as u8).done(),
            Self::Work(c, deed) => {
                let (kind, id) = match *deed {
                    Deed::Burner(n) => (n.min(2), 0),
                    Deed::Water => (3, 0),
                    Deed::Take => (4, 0),
                    Deed::Pour => (5, 0),
                    Deed::Add(id) => (6, id),
                };
                Out::new(28).cell(*c).u8(kind).id(id).done()
            }
            Self::Loose(look) => Out::new(27).u8(look.is_some() as u8).v3(look.unwrap_or([0.0; 3])).done(),
        }
    }

    /// `frame` without the length. None for anything out of order.
    pub fn decode(frame: &[u8]) -> Option<Self> {
        let mut r = In(frame);
        let message = match r.u8()? {
            1 => {
                if r.u32()? != MAGIC || r.u16()? != VERSION {
                    return None;
                }
                Self::Hello { name: r.text(NAME)? }
            }
            2 => Self::Move { pos: r.place()?, yaw: r.f32()?, pitch: r.f32()?.clamp(-1.6, 1.6) },
            3 => Self::Break(r.cell()?),
            4 => Self::Place(r.cell()?, r.block()?),
            5 => Self::Hit(r.u32()?),
            6 => Self::Order { helper: r.u32()?, order: Order::from_u8(r.u8()?)? },
            7 => Self::CallHelper,
            8 => Self::Craft(r.u8()?),
            9 => Self::Chat(r.text(CHAT)?),
            41 => Self::Command(r.text(CHAT)?),
            10 => Self::Rescue,
            42 => Self::Died(Cause::from_u8(r.u8()?)?),
            11 => Self::Touch(r.cell()?),
            12 => Self::Talk(r.u32()?),
            13 => Self::Board(r.cell()?),
            14 => Self::Join { body: r.u32()?, on: r.cell()? },
            15 => Self::Leave,
            16 => {
                let mut axis = || r.u8().filter(|v| *v < 3).map(|v| v as i8 - 1);
                Self::Steer([axis()?, axis()?])
            }
            17 => Self::Handle { car: r.u32()?, with: r.held()? },
            18 => Self::Unrail(r.u32()?),
            19 => Self::Call(Call::from_u8(r.u8()?)?),
            20 => Self::Hand(r.held()?),
            21 => Self::Care { animal: r.u32()?, with: r.held()? },
            22 => Self::Moor(r.cell()?),
            23 => Self::Eat(r.held()?),
            24 => Self::Cast(r.place().filter(|v| (0.5..1.5).contains(&length(*v)))?),
            25 => Self::Reel(r.flag()?),
            26 => Self::Draw,
            33 => Self::Toss(r.held()?, r.place().filter(|v| (0.5..1.5).contains(&length(*v)))?),
            29 => Self::Gear(Outfit::from_u8(r.u8()?)?),
            36 => Self::Bed(r.cell()?),
            37 => Self::Rise,
            38 => Self::Choose(r.u8()?),
            39 => Self::Hush,
            40 => Self::Read(r.cell()?),
            30 => Self::Study(r.cell()?, r.u8().filter(|t| (*t as usize) < crate::research::STUDIES.len())?),
            32 => {
                let c = r.cell()?;
                let mut part = || r.u8().filter(|w| *w <= 100);
                Self::Ring(c, [part()?, part()?, part()?])
            }
            31 => Self::Rods(r.cell()?, r.u8().filter(|w| *w <= 100)?),
            28 => {
                let (c, kind, id) = (r.cell()?, r.u8()?, r.id()?);
                Self::Work(c, match kind {
                    0..=2 => Deed::Burner(kind),
                    3 => Deed::Water,
                    4 => Deed::Take,
                    5 => Deed::Pour,
                    6 => Deed::Add(id),
                    _ => return None,
                })
            }
            27 => {
                let (goes, look) = (r.flag()?, r.place()?);
                Self::Loose(goes.then_some(look).filter(|v| (0.5..1.5).contains(&length(*v))))
            }
            _ => return None,
        };
        r.0.is_empty().then_some(message)
    }
}

impl ToGuest {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Welcome { id, seed, land, lake, survival, spawn, day_seconds, hour } => {
                Out::new(1).u32(MAGIC).u16(VERSION).u32(*id).u32(*seed).u8(*land).u8(lake.is_some() as u8).cell(lake.unwrap_or_default()).u8(*survival as u8).v3(*spawn).u32(*day_seconds).f32(*hour).done()
            }
            Self::Refused(why) => Out::new(2).text(why, CHAT).done(),
            Self::Edits(list) => {
                let mut o = Out::new(3);
                o.u16(list.len() as u16);
                for (c, id) in list {
                    o.cell(*c).id(*id);
                }
                o.done()
            }
            Self::Kept(list) | Self::Trodden(list) | Self::Cities(list) => {
                let mut o = Out::new(match self {
                    Self::Kept(_) => 46,
                    Self::Trodden(_) => 47,
                    _ => 48,
                });
                o.u16(list.len() as u16);
                for [x, z, n] in list {
                    o.u32(*x as u32).u32(*z as u32).u16(*n as u16);
                }
                o.done()
            }
            Self::Rain(list) => {
                let mut o = Out::new(45);
                o.u16(list.len() as u16);
                for (cell, level) in list {
                    o.cell(*cell).u8(level.is_some() as u8);
                    if let Some(value) = level {
                        o.f32(*value);
                    }
                }
                o.done()
            }
            Self::Joined { id, name } => Out::new(4).u32(*id).text(name, NAME).done(),
            Self::Left(id) => Out::new(5).u32(*id).done(),
            Self::People(list) => {
                let mut o = Out::new(6);
                o.u16(list.len() as u16);
                for p in list {
                    o.u32(p.id).v3(p.pos).f32(p.yaw).f32(p.pitch).u8(p.gear as u8).u8(p.bed.is_some() as u8);
                    if let Some(bed) = p.bed {
                        o.cell(bed);
                    }
                }
                o.done()
            }
            Self::Beasts(list) => {
                let mut o = Out::new(7);
                o.u16(list.len() as u16);
                for b in list {
                    o.u32(b.id).u8(b.species as u8).v3(b.pos).f32(b.ahead[0]).f32(b.ahead[2]).f32(b.stride);
                    o.u8(b.health).u8(b.hurt as u8).u32(b.master).u8(b.order as u8).u16(b.nature);
                    let (kind, f) = (match b.farm.tie { Tie::Free => 0, Tie::Hand(_) => 1, Tie::Post(_) => 2 }, &b.farm);
                    o.u8(f.kept as u8 | (f.wares <= 0.0) as u8 * 2 | f.lying as u8 * 4 | f.alert as u8 * 32 | (f.carries > 0.0) as u8 * 64 | kind << 3);
                    o.u8(f.genes.to_u8());
                    o.u8((f.young / YOUNG * 255.0).clamp(0.0, 255.0) as u8);
                    match f.tie {
                        Tie::Free => {}
                        Tie::Hand(id) => { o.u32(id); }
                        Tie::Post(c) => { o.cell(c); }
                    }
                }
                o.done()
            }
            Self::Things(list) => {
                let mut o = Out::new(8);
                o.u16(list.len() as u16);
                for t in list {
                    o.u32(t.key).u8(t.item as u8).id(t.id).v3(t.pos).turn(t.turn);
                }
                o.done()
            }
            Self::Body { id, pivot, tips, parts } => {
                let mut o = Out::new(9);
                o.u32(*id).v3(*pivot).u8(tips.is_some() as u8).v3(tips.unwrap_or_default());
                o.u16(parts.len() as u16);
                for (c, id) in parts {
                    o.cell(*c).id(*id);
                }
                o.done()
            }
            Self::Poses(list) => {
                let mut o = Out::new(10);
                o.u16(list.len() as u16);
                for p in list {
                    o.u32(p.id).v3(p.moved).turn(p.turn);
                }
                o.done()
            }
            Self::Burst { id, pos, count } => Out::new(11).id(*id).v3(*pos).u8(*count).done(),
            Self::Supplies(counts) => {
                let mut o = Out::new(12);
                for n in counts {
                    o.u16(*n);
                }
                o.done()
            }
            Self::Strike { damage, from, cause } => Out::new(13).f32(*damage).v3(*from).u8(*cause as u8).done(),
            Self::Died { name, cause } => Out::new(43).text(name, NAME).u8(*cause as u8).done(),
            Self::Deaths(n) => Out::new(44).u32(*n).done(),
            Self::Teleport(pos) => Out::new(14).v3(*pos).done(),
            Self::Chat { from, text } => Out::new(15).text(from, NAME).text(text, CHAT).done(),
            Self::Ice { holes, strains, breaks } => {
                let mut o = Out::new(34);
                o.u32(*breaks).u16(holes.len() as u16);
                for h in holes {
                    o.f32(h.at[0]).f32(h.at[1]).f32(h.wide).f32(h.cm);
                }
                o.u16(strains.len() as u16);
                for s in strains {
                    o.u32(s.person).f32(s.at[0]).f32(s.at[1]).f32(s.by);
                }
                o.done()
            }
            Self::Hour(hour) => Out::new(16).f32(*hour).done(),
            Self::Story(board) => {
                let mut o = Out::new(37);
                board.write(&mut o);
                o.done()
            }
            Self::Cue(cue) => {
                let mut o = Out::new(38);
                cue.write(&mut o);
                o.done()
            }
            Self::Night { lies, night } => Out::new(36).u8(*lies as u8).u8(night.abed).u8(night.needed).u8(night.shut as u8).done(),
            Self::Weather { season, kind, wet, snow, stage } => Out::new(17).u8(*kind as u8).f32(*season).f32(*wet).f32(*snow).f32(*stage).done(),
            Self::Ride { body, seat } => Out::new(19).u32(*body).v3(*seat).done(),
            Self::Cannot(why) => Out::new(20).u8(*why as u8).done(),
            Self::Cars(list) => {
                let mut o = Out::new(21);
                o.u16(list.len().min(MOST) as u16);
                for Car { turn, seen: s } in list.iter().take(MOST) {
                    let flags = s.burns as u8 | (s.whistles as u8) << 1 | (s.works as u8) << 2;
                    o.u32(s.id).id(s.kind).v3(s.pos).turn(*turn).f32(s.speed).u8(s.coal);
                    o.u8((s.water * 255.0) as u8).u8((s.steam * 255.0) as u8).u8(flags).id(s.load.0).u16(s.load.1);
                }
                o.done()
            }
            Self::Fishes(list) => {
                let mut o = Out::new(22);
                o.u16(list.len() as u16);
                for f in list {
                    o.u32(f.id).u8(f.kind as u8).f32(f.weight).v3(f.pos).v3(f.vel);
                }
                o.done()
            }
            Self::Lifts(list) => {
                let mut o = Out::new(30);
                o.u16(list.len() as u16);
                list.iter().for_each(|(c, h)| {
                    o.cell(*c).f32(*h);
                });
                o.done()
            }
            Self::Lines(list) => {
                let mut o = Out::new(23);
                o.u16(list.len() as u16);
                for (person, float, state, strain) in list {
                    o.u32(*person).v3(*float).u8(state.to_u8()).u8(*strain);
                }
                o.done()
            }
            Self::Labs { vessels, acid } => {
                let mut o = Out::new(27);
                o.u16(vessels.len() as u16);
                for (c, v) in vessels {
                    o.cell(*c).f32(v.heat).u8(v.burner).u8((v.fizz * 255.0) as u8).u8(v.stuff.len() as u8);
                    v.stuff.iter().for_each(|(s, n)| {
                        o.u8(*s as u8).f32(*n);
                    });
                }
                o.u16(acid.len() as u16);
                acid.iter().for_each(|c| {
                    o.cell(*c);
                });
                o.done()
            }
            Self::Research(r) => {
                let mut o = Out::new(31);
                o.u32(r.known);
                r.deeds.iter().for_each(|d| {
                    o.u32(*d);
                });
                o.done()
            }
            Self::Rings(list) => {
                let mut o = Out::new(33);
                o.u16(list.len() as u16);
                for (c, u) in list {
                    let (r, w, p) = (&u.ring, &u.wish, &u.parts);
                    o.cell(*c).f32(r.cold).f32(r.heat).f32(r.field).f32(r.gas).f32(r.fuel).f32(r.wear);
                    o.f32(w.field).f32(w.gas).f32(w.heating).f32(u.out.fusion).f32(u.out.power).f32(u.out.strain);
                    for n in [p.vessels, p.coils, p.coolers[0], p.coolers[1], p.heaters[0], p.heaters[1], p.pumps[0], p.pumps[1], p.turbines, u.news.0, u.news.1.map_or(0, |e| e as u8)] {
                        o.u8(n);
                    }
                }
                o.done()
            }
            Self::Boilers(list) => {
                let mut o = Out::new(35);
                o.u16(list.len() as u16);
                for (c, u) in list {
                    o.cell(*c).f32(u.fire.coal).f32(u.fire.fire).f32(u.fire.heat).f32(u.around.draught).f32(u.around.turbines).f32(u.power);
                    o.u8(u.around.water as u8).u8(u.flue.high).u8(u.flue.shut as u8);
                }
                o.done()
            }
            Self::Plants(list) => {
                let mut o = Out::new(32);
                o.u16(list.len() as u16);
                for (c, u) in list {
                    let k = &u.core;
                    o.cell(*c).f32(k.heat).f32(k.flux).f32(k.after).f32(k.fuel).f32(k.rods).f32(k.damage);
                    o.f32(u.wish).f32(u.plant.flow).f32(u.plant.turbines).f32(u.plant.hull).u8(u.plant.guard as u8);
                    o.f32(u.out.power).f32(u.out.rays).u8(u.pumps[0]).u8(u.pumps[1]).u8(u.turbines);
                }
                o.done()
            }
            Self::Arrows { arrows, draws } => {
                let mut o = Out::new(26);
                o.u16(arrows.len() as u16);
                for a in arrows {
                    let (kind, beast, at) = match a.held {
                        Held::Flies => (0, 0, [0.0; 3]),
                        Held::Block(_) => (1, 0, [0.0; 3]),
                        Held::Beast(id, at) => (2, id, at),
                    };
                    o.u32(a.id).u8(kind | (a.burns as u8) << 4).u32(beast).v3(a.pos).v3(a.vel).v3(at);
                }
                o.u16(draws.len() as u16);
                draws.iter().for_each(|(id, pull)| {
                    o.u32(*id).u8(*pull);
                });
                o.done()
            }
            Self::Volcanoes(all) => {
                let mut o = Out::new(42);
                o.u16(all.len() as u16);
                all.iter().for_each(|([x, z], age)| {
                    o.cell([*x, 0, *z]).f32(*age);
                });
                o.done()
            }
            Self::Flames { fire, spits } => {
                let mut o = Out::new(25);
                o.u16(fire.len() as u16);
                fire.iter().for_each(|(c, size)| {
                    o.cell(*c).u8(*size);
                });
                o.u16(spits.len() as u16);
                spits.iter().for_each(|(c, id, done)| {
                    o.cell(*c).id(*id).u8(*done);
                });
                o.done()
            }
            Self::Angled(news) => {
                let (n, kind, weight) = match *news {
                    Bite::Splash => (0, 0, 0.0),
                    Bite::Bites => (1, 0, 0.0),
                    Bite::Hooked => (2, 0, 0.0),
                    Bite::Snapped => (3, 0, 0.0),
                    Bite::Escaped => (4, 0, 0.0),
                    Bite::Caught(kind, weight) => (5, kind as u8, weight),
                    Bite::Grips => (6, 0, 0.0),
                    Bite::Tamed => (7, 0, 0.0),
                    Bite::Silk => (8, 0, 0.0),
                    Bite::Enraged => (9, 0, 0.0),
                    Bite::Off => (10, 0, 0.0),
                };
                Out::new(24).u8(n).u8(kind).f32(weight).done()
            }
            Self::Found(f) => {
                let mut o = Out::new(29);
                o.u8(f.goods.len().min(8) as u8);
                f.goods.iter().take(8).for_each(|g| {
                    o.id(g.0).u16(g.1);
                });
                let c = f.chart.unwrap_or(Chart { at: [0; 3], kind: crate::land::Kind::Tower, seen: false });
                o.u8(f.chart.is_some() as u8).cell(c.at).u8(c.kind as u8).done()
            }
            Self::Word(word) => {
                let (kind, a, b) = match *word {
                    Word::Watched => (0, 0, 0),
                    Word::Nothing => (1, 0, 0),
                    Word::Lacks(id, count) => (2, id, count),
                    Word::Done => (3, 0, 0),
                    Word::Better(skill, level) => (4, skill as u16, level as u16),
                    Word::Wronged(name) => (5, name as u16, 0),
                    Word::Halt(why) => (6, why as u16, 0),
                };
                Out::new(28).u8(kind).u16(a).u16(b).done()
            }
            Self::Speech(s) => {
                let Favour { want, give } = s.favour;
                let mut o = Out::new(18);
                o.u8(s.name).u8(s.thanks as u8).id(want.0).u16(want.1).id(give.0).u16(give.1);
                let (good, [x, z]) = s.rumour.unwrap_or((0, [0; 2]));
                o.u8(s.trade as u8).u8(s.friend).u8(s.sulks as u8).id(good).cell([x, 0, z]).done()
            }
        }
    }

    pub fn decode(frame: &[u8]) -> Option<Self> {
        let mut r = In(frame);
        let message = match r.u8()? {
            1 => {
                if r.u32()? != MAGIC || r.u16()? != VERSION {
                    return None;
                }
                Self::Welcome {
                    id: r.u32()?,
                    seed: r.u32()?,
                    land: crate::land::known(r.u8()? as u64),
                    lake: {
                        let (there, at) = (r.flag()?, r.cell()?);
                        (there && at[1] == crate::world::SEA_LEVEL + 1).then_some(at)
                    },
                    survival: r.flag()?,
                    spawn: r.place()?,
                    day_seconds: r.u32()?.clamp(60, 86400),
                    hour: r.f32()?.clamp(0.0, 24.0),
                }
            }
            2 => Self::Refused(r.text(CHAT)?),
            3 => Self::Edits(r.list(12, |r| Some((r.cell()?, r.block()?)))?),
            46 => Self::Kept(r.list(10, |r| Some([r.u32()? as i32, r.u32()? as i32, r.u16()? as i32]))?),
            47 => Self::Trodden(r.list(10, |r| Some([r.u32()? as i32, r.u32()? as i32, r.u16()? as i32]))?),
            48 => Self::Cities(r.list(10, |r| Some([r.u32()? as i32, r.u32()? as i32, r.u16()? as i32]))?),
            45 => Self::Rain(r.list(11, |r| {
                let cell = r.cell()?;
                let level = if r.flag()? { Some(r.f32().filter(|v| (0.0..=1.0).contains(v))?) } else { None };
                Some((cell, level))
            })?),
            4 => Self::Joined { id: r.u32()?, name: r.text(NAME)? },
            5 => Self::Left(r.u32()?),
            6 => Self::People(r.list(25, |r| {
                Some(Look { id: r.u32()?, pos: r.place()?, yaw: r.f32()?, pitch: r.f32()?, gear: Outfit::from_u8(r.u8()?)?, bed: if r.u8()? == 1 { Some(r.cell()?) } else { None } })
            })?),
            7 => Self::Beasts(r.list(41, |r| {
                Some(Beast {
                    id: r.u32()?,
                    species: Species::from_u8(r.u8()?)?,
                    pos: r.place()?,
                    ahead: [r.f32()?.clamp(-1.0, 1.0), 0.0, r.f32()?.clamp(-1.0, 1.0)],
                    stride: r.f32()?,
                    health: r.u8()?,
                    hurt: r.flag()?,
                    master: r.u32()?,
                    order: Order::from_u8(r.u8()?)?,
                    nature: r.u16().filter(|n| crate::life::spider::Nature::from_u16(*n).is_some())?,
                    farm: r.farm()?,
                })
            })?),
            8 => Self::Things(r.list(25, |r| {
                Some(Thing { key: r.u32()?, item: r.flag()?, id: r.held()?, pos: r.place()?, turn: r.turn()? })
            })?),
            9 => {
                let (id, pivot, tree, side) = (r.u32()?, r.place()?, r.flag()?, r.place()?);
                let parts = r.list(12, |r| Some((r.cell()?, r.block()?)))?;
                Self::Body { id, pivot, tips: tree.then_some(side), parts }
            }
            10 => Self::Poses(r.list(22, |r| Some(Pose { id: r.u32()?, moved: r.place()?, turn: r.turn()? }))?),
            11 => Self::Burst { id: r.block()?, pos: r.place()?, count: r.u8()? },
            12 => {
                let mut counts = [0; block::KINDS];
                for n in &mut counts {
                    *n = r.u16()?;
                }
                Self::Supplies(counts)
            }
            13 => Self::Strike { damage: r.f32()?.clamp(0.0, 100.0), from: r.place()?, cause: Cause::from_u8(r.u8()?)? },
            43 => Self::Died { name: r.text(NAME)?, cause: Cause::from_u8(r.u8()?)? },
            44 => Self::Deaths(r.u32()?),
            14 => Self::Teleport(r.place()?),
            15 => Self::Chat { from: r.text(NAME)?, text: r.text(CHAT)? },
            37 => Self::Story(Board::read(&mut r)?),
            38 => Self::Cue(Cue::read(&mut r)?),
            36 => Self::Night { lies: r.u8()? == 1, night: Night { abed: r.u8()?, needed: r.u8()?, shut: r.u8()? == 1 } },
            34 => {
                fn point(r: &mut In) -> Option<[f32; 2]> {
                    let at = [r.f32()?, r.f32()?];
                    at.iter().all(|v| v.abs() < BORDER).then_some(at)
                }
                Self::Ice {
                    breaks: r.u32()?,
                    holes: r.list(16, |r| Some(Hole { at: point(r)?, wide: r.f32()?.clamp(0.0, 12.0), cm: r.f32()?.clamp(0.0, 100.0) }))?,
                    strains: r.list(16, |r| Some(Strain { person: r.u32()?, at: point(r)?, by: r.f32()?.clamp(0.0, 1.0) }))?,
                }
            }
            16 => Self::Hour(r.f32()?.clamp(0.0, 24.0)),
            17 => {
                let kind = Kind::from_u8(r.u8()?)?;
                Self::Weather { kind, season: r.f32()?.clamp(0.0, 3.999), wet: r.f32()?.clamp(0.0, 1.0), snow: r.f32()?.clamp(0.0, 1.0), stage: r.f32()?.clamp(-1.0, 1.0) }
            }
            19 => Self::Ride { body: r.u32()?, seat: r.place()? },
            20 => Self::Cannot(Refusal::from_u8(r.u8()?)?),
            21 => Self::Cars(r.list(36, |r| {
                let (id, kind) = (r.u32()?, r.block().filter(|k| block::is_vehicle(*k))?);
                let (pos, turn, speed) = (r.place()?, r.turn()?, r.f32()?.clamp(-20.0, 20.0));
                let (coal, water, steam) = (r.u8()?, r.u8()? as f32 / 255.0, r.u8()? as f32 / 255.0);
                let (flags, load) = (r.u8()?, (r.block()?, r.u16()?));
                let [burns, whistles, works] = [0, 1, 2].map(|bit| flags >> bit & 1 == 1);
                Some(Car { turn, seen: Seen { id, kind, pos, turn: crate::math::Turn::NONE, speed, roll: 0.0, coal, water, steam, burns, whistles, works, load } })
            }).filter(|l| l.len() <= MOST)?),
            22 => Self::Fishes(r.list(33, |r| {
                let (id, kind) = (r.u32()?, fish::Kind::from_u8(r.u8()?)?);
                Some(Swimmer { id, kind, weight: r.f32()?.clamp(0.05, 50.0), pos: r.place()?, vel: r.place().filter(|v| length(*v) < 20.0)? })
            }).filter(|l| l.len() <= MOST)?),
            30 => Self::Lifts(r.list(8, |r| Some((r.cell()?, r.f32().filter(|h| (0.0..200.0).contains(h))?)))?),
            23 => Self::Lines(r.list(18, |r| Some((r.u32()?, r.place()?, State::from_u8(r.u8()?)?, r.u8()?))).filter(|l| l.len() <= 32)?),
            24 => {
                let (n, kind, weight) = (r.u8()?, fish::Kind::from_u8(r.u8()?)?, r.f32()?.clamp(0.0, 50.0));
                let all = [Bite::Splash, Bite::Bites, Bite::Hooked, Bite::Snapped, Bite::Escaped, Bite::Caught(kind, weight), Bite::Grips, Bite::Tamed, Bite::Silk, Bite::Enraged, Bite::Off];
                Self::Angled(*all.get(n as usize)?)
            }
            27 => Self::Labs {
                vessels: r.list(19, |r| {
                    let c = r.cell()?;
                    let heat = r.f32().filter(|h| (0.0..2000.0).contains(h))?;
                    let burner = r.u8().filter(|b| *b < 3)?;
                    let mut v = Vessel { heat, burner, fizz: r.u8()? as f32 / 255.0, ..Vessel::default() };
                    for _ in 0..r.u8()?.min(Stuff::ALL.len() as u8) {
                        let s = Stuff::from_u8(r.u8()?)?;
                        v.stuff.insert(s, r.f32().filter(|n| (0.0..100.0).contains(n))?);
                    }
                    Some((c, v))
                }).filter(|l| l.len() <= 64)?,
                acid: r.list(12, |r| r.cell()).filter(|l| l.len() <= 64)?,
            },
            31 => {
                let mut research = Research { known: r.u32()? & crate::research::ALL, ..Research::default() };
                for d in &mut research.deeds {
                    *d = r.u32()?;
                }
                Self::Research(research)
            }
            33 => Self::Rings(r.list(69, |r| {
                let c = r.cell()?;
                let (cold, heat) = (r.f32()?.clamp(0.0, 300.0), r.f32()?.clamp(0.0, 600.0));
                let mut part = || r.f32().map(|v| v.clamp(0.0, 1.0));
                let ring = Ring { cold, heat, field: part()?, gas: part()?, fuel: part()?, wear: part()? };
                let wish = Wish { field: part()?, gas: part()?, heating: part()? };
                let out = Burn { fusion: r.f32()?.max(0.0), power: r.f32()?.max(0.0), strain: r.f32()?.max(0.0), event: None };
                let parts = ring::Parts { vessels: r.u8()?, coils: r.u8()?, coolers: [r.u8()?, r.u8()?], heaters: [r.u8()?, r.u8()?], pumps: [r.u8()?, r.u8()?], turbines: r.u8()? };
                let news = (r.u8()?, Event::of(r.u8()?));
                Some((c, ring::Unit { ring, wish, parts, out, news }))
            }).filter(|l| l.len() <= 16)?),
            35 => Self::Boilers(r.list(39, |r| {
                let c = r.cell()?;
                let fire = firebox::Firebox { coal: r.f32()?.clamp(0.0, firebox::BUNKER), fire: r.f32()?.clamp(0.0, 1.0), heat: r.f32()?.clamp(0.0, firebox::PLUG) };
                let (draught, turbines, power) = (r.f32()?.max(0.0), r.f32()?.max(0.0), r.f32()?.max(0.0));
                let around = firebox::Around { draught, turbines, water: r.flag()? };
                Some((c, steam::Unit { fire, around, power, flue: steam::Flue { high: r.u8()?, shut: r.flag()? } }))
            }).filter(|l| l.len() <= 16)?),
            32 => Self::Plants(r.list(62, |r| {
                let c = r.cell()?;
                let heat = r.f32()?.clamp(0.0, 3000.0);
                let mut part = || r.f32().map(|v| v.clamp(0.0, 1.0));
                let core = Core { heat, flux: part()?, after: part()?, fuel: part()?, rods: part()?, damage: part()? };
                let (wish, flow) = (part()?, part()?);
                let plant = Plant { flow, turbines: r.f32()?.max(0.0), hull: r.f32()?.clamp(0.0, 1.0), guard: r.flag()? };
                let out = Yield { power: r.f32()?.max(0.0), rays: r.f32()?.clamp(0.0, 1.0), ..Yield::default() };
                Some((c, Unit { core, plant, out, wish, pumps: [r.u8()?, r.u8()?], turbines: r.u8()? }))
            }).filter(|l| l.len() <= 16)?),
            26 => Self::Arrows {
                arrows: r.list(45, |r| {
                    let (id, kind, beast) = (r.u32()?, r.u8()?, r.u32()?);
                    let (pos, vel, at) = (r.place()?, r.place().filter(|v| length(*v) < 80.0)?, r.place().filter(|v| length(*v) < 8.0)?);
                    let held = match kind & 15 {
                        0 => Held::Flies,
                        1 => Held::Block(crate::math::cell(pos)),
                        2 => Held::Beast(beast, at),
                        _ => return None,
                    };
                    Some(Arrow::shown(id, pos, vel, held, kind >> 4 == 1))
                }).filter(|l| l.len() <= crate::archery::MOST)?,
                draws: r.list(5, |r| Some((r.u32()?, r.u8()?))).filter(|l| l.len() <= 32)?,
            },
            42 => Self::Volcanoes(r.list(14, |r| {
                let [x, _, z] = r.cell()?;
                Some(([x, z], r.f32().filter(|age| (0.0..1000.0).contains(age))?))
            }).filter(|l| l.len() <= 16)?),
            25 => Self::Flames {
                fire: r.list(11, |r| Some((r.cell()?, r.u8()?))).filter(|l| l.len() <= crate::fire::MOST)?,
                spits: r.list(13, |r| Some((r.cell()?, r.id().filter(|&id| crate::hearth::roasted(id).is_some())?, r.u8()?))).filter(|l| l.len() <= 64)?,
            },
            29 => {
                let mut goods = Vec::new();
                for _ in 0..r.u8()?.min(8) {
                    goods.push((r.id().filter(|&id| block::is_collectible(id))?, r.u16()?));
                }
                let (some, at, kind) = (r.flag()?, r.cell()?, hoard::kind(r.u8()?)?);
                Self::Found(Found { goods, chart: some.then_some(Chart { at, kind, seen: false }) })
            }
            28 => {
                let (kind, a, b) = (r.u8()?, r.u16()?, r.u16()?);
                let small = u8::try_from(a);
                Self::Word(match kind {
                    0 => Word::Watched,
                    1 => Word::Nothing,
                    2 => Word::Lacks(Some(a).filter(|&id| block::is_collectible(id))?, b),
                    3 => Word::Done,
                    4 => Word::Better(Skill::from_u8(small.ok()?)?, b.min(5) as u8),
                    6 => Word::Halt(crate::physics::layer::Halt::from_u8(small.ok()?)?),
                    5 => Word::Wronged(small.ok().filter(|n| (*n as usize) < NAMES.len())?),
                    _ => return None,
                })
            }
            18 => {
                let name = r.u8().filter(|n| (*n as usize) < NAMES.len())?;
                let thanks = r.flag()?;
                // Goods have names, states of a circuit do not.
                let mut goods = || Some((r.id().filter(|&id| block::is_collectible(id))?, r.u16()?));
                let favour = Favour { want: goods()?, give: goods()? };
                let (trade, friend, sulks, good) = (Trade::from_u8(r.u8()?)?, r.u8()?, r.flag()?, r.id()?);
                let [x, _, z] = r.cell()?;
                let rumour = block::is_collectible(good).then_some((good, [x, z]));
                Self::Speech(Speech { name, thanks, favour, trade, friend, sulks, rumour })
            }
            _ => return None,
        };
        r.0.is_empty().then_some(message)
    }
}

/// Collects bytes and hands out whole frames.
#[derive(Default)]
pub struct Frames {
    bytes: Vec<u8>,
    at: usize,
}

impl Frames {
    pub fn push(&mut self, more: &[u8]) {
        self.bytes.drain(..self.at);
        self.at = 0;
        self.bytes.extend_from_slice(more);
    }

    /// The next frame without its length. An error if it is empty or longer
    /// than `limit`: the other side does not speak this language.
    pub fn next(&mut self, limit: usize) -> Result<Option<Vec<u8>>, ()> {
        let left = &self.bytes[self.at..];
        let Some((head, rest)) = left.split_first_chunk::<2>() else { return Ok(None) };
        let len = u16::from_le_bytes(*head) as usize;
        if len == 0 || len > limit {
            return Err(());
        }
        let Some(frame) = rest.get(..len) else { return Ok(None) };
        let frame = frame.to_vec();
        self.at += 2 + len;
        Ok(Some(frame))
    }
}
