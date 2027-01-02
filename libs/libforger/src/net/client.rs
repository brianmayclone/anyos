//! The side of a guest: wishes go out, the world comes in.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use super::protocol::*;
use crate::land::kept::{Kept, Rows};
use crate::angling::{fish::Fish, Line};
use crate::block;
use crate::life::Creature;
use crate::math::*;
use crate::physics::bodies::{Body, Cube, Kind};
use crate::sim::volcano::Awake;
use crate::sim::Sim;
use crate::survival::Cause;
use crate::world::World;

/// Seconds between two reports of the own place.
const BEAT: f32 = 0.05;

#[derive(Clone)]
pub struct Other {
    pub id: u32,
    pub name: String,
    pub pos: V3,
    pub yaw: f32,
    pub pitch: f32,
    pub stride: f32,
    pub gear: crate::survival::Outfit,
    pub bed: Option<[i32; 3]>,
    goal: V3,
    seen: bool,
}

/// What the game has to do with itself.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Speech(crate::life::village::Speech),
    Story(super::telling::Board),
    Cue(super::telling::Cue),
    Cannot(crate::physics::craft::Refusal),
    Angled(crate::angling::News),
    Word(crate::life::learn::Word),
    Found(crate::land::hoard::Found),
    /// The world is known, begin to play here.
    Begin { survival: bool, spawn: V3, day_seconds: u32, hour: f32 },
    Supplies([u16; block::KINDS]),
    Strike { damage: f32, from: V3, cause: Cause },
    /// Somebody else has died.
    Died { name: String, cause: Cause },
    /// How often this player has died here before.
    Deaths(u32),
    Teleport(V3),
    Hour(f32),
    Night { lies: bool, night: crate::rest::Night },
    /// An explosion here.
    Blast(V3),
    Said { from: String, text: String },
    /// The game is over for this reason.
    Lost(String),
}

pub struct Client {
    pub id: u32,
    pub others: Vec<Other>,
    pub out: Vec<u8>,
    frames: Frames,
    /// Chunks that stay as they are, until the world begins.
    kept: Rows,
    trodden: Rows,
    cities: Rows,
    beat: f32,
    /// Places to glide to: cubes by key, creatures by number.
    cubes: BTreeMap<u32, V3>,
    beasts: BTreeMap<u32, V3>,
    poses: BTreeMap<u32, (V3, Turn)>,
    cars: BTreeMap<u32, (V3, Turn)>,
    /// Fish by number, floats by person.
    fishes: BTreeMap<u32, V3>,
    floats: BTreeMap<u32, V3>,
    /// Body and seat of the craft this player is on.
    pub ride: Option<(u32, V3)>,
    wish: [i8; 2],
    hand: block::Id,
    /// Bodies announced but not yet moved by a pose.
    pub begun: bool,
    /// Whether the weather of the server is known.
    sky: bool,
}

impl Client {
    pub fn new(name: &str) -> Self {
        Self {
            id: 0,
            others: Vec::new(),
            out: ToServer::Hello { name: String::from(name) }.encode(),
            kept: Rows::new(),
            trodden: Rows::new(),
            cities: Rows::new(),
            frames: Frames::default(),
            beat: 0.0,
            cubes: BTreeMap::new(),
            beasts: BTreeMap::new(),
            poses: BTreeMap::new(),
            cars: BTreeMap::new(),
            fishes: BTreeMap::new(),
            floats: BTreeMap::new(),
            ride: None,
            wish: [0; 2],
            hand: block::AIR,
            begun: false,
            sky: false,
        }
    }

    pub fn send(&mut self, message: ToServer) {
        self.out.extend(message.encode());
    }

    /// Bytes from the server. `sim` holds what the guest sees of its world.
    pub fn receive(&mut self, bytes: &[u8], sim: &mut Sim) -> Vec<News> {
        let mut news = Vec::new();
        self.frames.push(bytes);
        loop {
            let message = match self.frames.next(SERVER_FRAME) {
                Ok(None) => return news,
                Ok(Some(frame)) => ToGuest::decode(&frame),
                Err(()) => None,
            };
            let Some(message) = message.filter(|m| self.begun || matches!(m, ToGuest::Kept(_) | ToGuest::Trodden(_) | ToGuest::Cities(_) | ToGuest::Welcome { .. } | ToGuest::Refused(_))) else {
                news.push(News::Lost(String::from("The server sent data this game does not understand.")));
                return news;
            };
            self.take(message, sim, &mut news);
        }
    }

    fn take(&mut self, message: ToGuest, sim: &mut Sim, news: &mut Vec<News>) {
        match message {
            ToGuest::Welcome { id, seed, land, lake, survival, spawn, day_seconds, hour } => {
                let mut world = World::with_land(seed, land);
                let [kept, trodden] = [&mut self.kept, &mut self.trodden].map(|rows| Kept::of(&core::mem::take(rows)));
                world.settle(lake, kept, trodden);
                let cities = core::mem::take(&mut self.cities);
                if !cities.is_empty() {
                    world.found_cities(&cities);
                }
                *sim = Sim::new(world);
                self.id = id;
                self.begun = true;
                news.push(News::Begin { survival, spawn, day_seconds, hour });
            }
            ToGuest::Kept(rows) if !self.begun && self.kept.len() < 1 << 20 => self.kept.extend(rows),
            ToGuest::Trodden(rows) if !self.begun && self.trodden.len() < 1 << 20 => self.trodden.extend(rows),
            ToGuest::Kept(_) | ToGuest::Trodden(_) => {}
            ToGuest::Cities(rows) if self.begun => sim.world.hear_of_city(&rows),
            ToGuest::Cities(rows) if self.cities.len() < 1 << 20 => self.cities.extend(rows),
            ToGuest::Cities(_) => {}
            ToGuest::Refused(why) => news.push(News::Lost(why)),
            ToGuest::Edits(list) => {
                for ([x, y, z], id) in list {
                    sim.world.set_block(x, y, z, id);
                }
                sim.world.journal.clear();
            }
            ToGuest::Rain(list) => {
                for (cell, level) in list {
                    sim.world.receive_rain(cell, level);
                }
            }
            ToGuest::Joined { id, name } => {
                self.others.retain(|o| o.id != id);
                self.others.push(Other { id, name, pos: [0.0; 3], yaw: 0.0, pitch: 0.0, stride: 0.0, gear: Default::default(), bed: None, goal: [0.0; 3], seen: false });
            }
            ToGuest::Left(id) => self.others.retain(|o| o.id != id),
            ToGuest::People(list) => {
                for o in &mut self.others {
                    let Some(look) = list.iter().find(|l| l.id == o.id) else {
                        o.seen = false;
                        continue;
                    };
                    o.goal = look.pos;
                    if !o.seen {
                        o.pos = look.pos;
                    }
                    o.seen = true;
                    (o.yaw, o.pitch, o.gear, o.bed) = (look.yaw, look.pitch, look.gear, look.bed);
                }
            }
            ToGuest::Beasts(list) => {
                self.beasts.clear();
                let mut old = core::mem::take(&mut sim.life.creatures);
                for b in list {
                    self.beasts.insert(b.id, b.pos);
                    let known = old.iter().position(|c| c.id == b.id).map(|at| old.swap_remove(at));
                    let mut c = known.unwrap_or_else(|| Creature::shown(b.id, b.species, b.pos));
                    c.ahead = if length(b.ahead) > 0.1 { normalize(b.ahead) } else { [0.0, 0.0, -1.0] };
                    c.stride = b.stride;
                    // How far it has turned over is up to the picture.
                    let turned = c.nature.turned;
                    c.nature = crate::life::spider::Nature::from_u16(b.nature).unwrap_or_default();
                    c.nature.turned = turned;
                    c.health = b.health as f32 / 255.0 * c.whole();
                    c.hurt = if b.hurt { 0.0 } else { 9.0 };
                    c.master = b.master;
                    c.farm = b.farm;
                    c.order = b.order;
                    sim.life.creatures.push(c);
                }
            }
            ToGuest::Things(list) => {
                self.cubes.clear();
                let mut old: BTreeMap<u32, Cube> = BTreeMap::new();
                for c in core::mem::take(&mut sim.bodies.cubes) {
                    // Chips live here alone.
                    if c.kind == Kind::Chip { sim.bodies.cubes.push(c) } else { old.insert(c.key, c); }
                }
                for t in list {
                    self.cubes.insert(t.key, t.pos);
                    let kind = if t.item { Kind::Item } else { Kind::Loose };
                    let mut cube = old.remove(&t.key).unwrap_or_else(|| Cube::shown(t.key, kind, t.id, t.pos));
                    cube.turn = unpacked(t.turn);
                    sim.bodies.cubes.push(cube);
                }
            }
            ToGuest::Body { id, pivot, tips, parts } => {
                if !parts.is_empty() && sim.bodies.bodies.len() < 64 {
                    sim.bodies.bodies.retain(|b| b.id != id);
                    sim.bodies.bodies.push(Body::shown(id, pivot, tips, parts));
                }
            }
            ToGuest::Poses(list) => {
                self.poses.clear();
                sim.bodies.bodies.retain_mut(|b| {
                    let Some(pose) = list.iter().find(|p| p.id == b.id) else { return false };
                    self.poses.insert(b.id, (pose.moved, unpacked(pose.turn)));
                    true
                });
            }
            ToGuest::Burst { id, pos, count } => {
                if id == block::TORCH && count >= 40 {
                    news.push(News::Blast(pos));
                }
                sim.bodies.chips(id, pos, count.min(40) as usize, if count >= 40 { 9.0 } else { 2.6 });
            }
            ToGuest::Supplies(counts) => news.push(News::Supplies(counts)),
            ToGuest::Ice { holes, strains, breaks } => {
                let ice = &mut sim.world.ice;
                (ice.holes, ice.strains, ice.breaks) = (holes, strains, breaks);
                ice.changes += 1;
            }
            ToGuest::Strike { damage, from, cause } => news.push(News::Strike { damage, from, cause }),
            ToGuest::Died { name, cause } => news.push(News::Died { name, cause }),
            ToGuest::Deaths(n) => news.push(News::Deaths(n)),
            ToGuest::Teleport(pos) => news.push(News::Teleport(pos)),
            ToGuest::Chat { from, text } => news.push(News::Said { from, text }),
            ToGuest::Ride { body, seat } => {
                self.ride = (body != 0).then_some((body, seat));
                self.wish = [0; 2];
            }
            ToGuest::Cars(list) => {
                self.cars.clear();
                let old = core::mem::take(&mut sim.rails.seen);
                for car in list {
                    let (goal, turn) = (car.seen.pos, unpacked(car.turn));
                    let mut seen = car.seen;
                    self.cars.insert(seen.id, (goal, turn));
                    seen.turn = turn;
                    if let Some(known) = old.iter().find(|o| o.id == seen.id) {
                        (seen.pos, seen.turn, seen.roll) = (known.pos, known.turn, known.roll);
                    }
                    sim.rails.seen.push(seen);
                }
            }
            ToGuest::Fishes(list) => {
                self.fishes.clear();
                let mut old = core::mem::take(&mut sim.angling.shoal.fish);
                for f in list {
                    self.fishes.insert(f.id, f.pos);
                    let known = old.iter().position(|o| o.id == f.id).map(|at| old.swap_remove(at));
                    let mut fish = known.unwrap_or_else(|| Fish::new(f.id, f.kind, f.weight, f.pos));
                    fish.vel = f.vel;
                    sim.angling.shoal.fish.push(fish);
                }
            }
            ToGuest::Lifts(list) => sim.machines.lifts.told.extend(list),
            ToGuest::Lines(list) => {
                self.floats.clear();
                let old = core::mem::take(&mut sim.angling.lines);
                for (person, float, state, strain) in list {
                    self.floats.insert(person, float);
                    let mut line = Line::shown(person, float, state, strain as f32 / 255.0);
                    if let Some(known) = old.iter().find(|o| o.person == person) {
                        (line.float, line.reels) = (known.float, known.reels);
                    }
                    sim.angling.lines.push(line);
                }
            }
            ToGuest::Labs { vessels, acid } => {
                sim.labs.vessels = vessels.into_iter().collect();
                sim.uses.acid = acid.into_iter().map(|c| (c, 0.0)).collect();
            }
            ToGuest::Research(research) => sim.science.research = research,
            ToGuest::Plants(list) => sim.reactors.units = list.into_iter().collect(),
            ToGuest::Boilers(list) => sim.boilers.units = list.into_iter().collect(),
            ToGuest::Rings(list) => sim.rings.units = list.into_iter().collect(),
            ToGuest::Arrows { arrows, draws } => {
                let own = self.id;
                sim.archery.arrows = arrows;
                sim.archery.draws.retain(|d| d.0 == own);
                sim.archery.draws.extend(draws.into_iter().map(|(id, pull)| (id, crate::archery::held_for(pull as f32 / 255.0))));
            }
            ToGuest::Volcanoes(all) => {
                let lines = &sim.world.lines;
                sim.volcanoes.awake = all.into_iter().filter_map(|([x, z], age)| Some(Awake { of: lines.volcano(x, z)?, age })).collect();
            }
            ToGuest::Flames { fire, spits } => {
                sim.fire.flames = fire.into_iter().map(|(c, size)| (c, crate::fire::Flame::shown(size as f32 / 255.0))).collect();
                sim.hearths.spits = spits.into_iter().map(|(c, id, done)| (c, (id, done as f32 / 255.0))).collect();
            }
            ToGuest::Angled(what) => news.push(News::Angled(what)),
            ToGuest::Found(found) => news.push(News::Found(found)),
            ToGuest::Word(word) => news.push(News::Word(word)),
            ToGuest::Cannot(why) => news.push(News::Cannot(why)),
            ToGuest::Story(board) => news.push(News::Story(board)),
            ToGuest::Cue(cue) => news.push(News::Cue(cue)),
            ToGuest::Speech(speech) => news.push(News::Speech(speech)),
            ToGuest::Hour(hour) => news.push(News::Hour(hour)),
            ToGuest::Night { lies, night } => news.push(News::Night { lies, night }),
            ToGuest::Weather { season, kind, wet, snow, stage } => {
                sim.weather.set(season, kind, wet, snow);
                sim.weather.stage = stage;
                // It was like that before this guest came.
                if !core::mem::replace(&mut self.sky, true) {
                    sim.weather.settle();
                }
            }
        }
    }

    /// Let everything glide towards its last known place and report the own.
    /// Tell the server what is in the hand now.
    pub fn hold(&mut self, id: block::Id) {
        if id != self.hand {
            self.hand = id;
            self.send(ToServer::Hand(id));
        }
    }

    pub fn step(&mut self, sim: &mut Sim, pos: V3, yaw: f32, pitch: f32, dt: f32) {
        sim.world.build_cities_as_guest(&[pos]);
        let k = (dt * 16.0).min(1.0);
        let glide = |at: &mut V3, goal: V3| {
            let way = sub(goal, *at);
            // Far jumps are no walk.
            *at = if length(way) > 6.0 { goal } else { add(*at, scale(way, k)) };
        };
        for o in &mut self.others {
            let before = o.pos;
            glide(&mut o.pos, o.goal);
            let way = sub(o.pos, before);
            o.stride += sqrt(way[0] * way[0] + way[2] * way[2]);
        }
        sim.archery.follow(dt);
        sim.machines.look(&mut sim.world, dt);
        sim.machines.lifts.follow(k);
        for c in &mut sim.life.creatures {
            if let Some(&goal) = self.beasts.get(&c.id) {
                glide(&mut c.pos, goal);
            }
            c.grounded = true;
            c.pose(dt);
            if c.is_animal() {
                c.make_room(&sim.world);
            }
        }
        for f in &mut sim.angling.shoal.fish {
            if let Some(&goal) = self.fishes.get(&f.id) {
                glide(&mut f.pos, goal);
            }
            f.pose(dt);
        }
        for l in &mut sim.angling.lines {
            if let Some(&goal) = self.floats.get(&l.person) {
                glide(&mut l.float, goal);
            }
        }
        for c in &mut sim.bodies.cubes {
            if c.kind != Kind::Chip {
                if let Some(&goal) = self.cubes.get(&c.key) {
                    glide(&mut c.pos, goal);
                }
            }
        }
        for b in &mut sim.bodies.bodies {
            if let Some(&(goal, turn)) = self.poses.get(&b.id) {
                glide(&mut b.moved, goal);
                for (axis, to) in b.turn.0.iter_mut().zip(turn.0) {
                    *axis = add(*axis, scale(sub(to, *axis), k));
                }
                b.turn.spin([0.0; 3]);
            }
        }
        for s in &mut sim.rails.seen {
            if let Some(&(goal, turn)) = self.cars.get(&s.id) {
                glide(&mut s.pos, goal);
                for (axis, to) in s.turn.0.iter_mut().zip(turn.0) {
                    *axis = add(*axis, scale(sub(to, *axis), k));
                }
                s.turn.spin([0.0; 3]);
            }
            let round = core::f32::consts::TAU;
            s.roll += s.speed * dt / crate::physics::train::WHEEL;
            s.roll -= floor(s.roll / round) as f32 * round;
        }
        sim.bodies.step_chips(&sim.world, dt);
        sim.bodies.bursts.clear();
        sim.world.sparks.clear();
        sim.world.loosened.clear();
        sim.world.undermined.clear();
        sim.world.stirred.clear();
        sim.weather.step(dt, true);
        sim.soak(&[], dt);
        self.beat -= dt;
        if self.begun && self.beat <= 0.0 {
            self.beat = BEAT;
            self.send(ToServer::Move { pos, yaw, pitch });
        }
    }

    /// Tell how a craft is to be steered, when that changes.
    pub fn steer(&mut self, wish: [i8; 2]) {
        if wish != self.wish {
            self.wish = wish;
            self.send(ToServer::Steer(wish));
        }
    }

    pub fn seen(&self) -> impl Iterator<Item = &Other> {
        self.others.iter().filter(|o| o.seen)
    }
}

impl Other {
}

fn unpacked(t: [i8; 6]) -> Turn {
    let v = t.map(|v| v as f32 / 127.0);
    let mut turn = Turn([[v[0], v[1], v[2]], [v[3], v[4], v[5]], [0.0; 3]]);
    turn.spin([0.0; 3]);
    turn
}
