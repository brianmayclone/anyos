//! The deciding side. It takes the bytes of every guest, checks each wish
//! against the rules and the place of the guest, and tells what happened.

use alloc::string::String;
use alloc::vec::Vec;

use super::telling::{Board, Cue};
use super::protocol::*;
use crate::block;
use crate::inventory::Inventory;
use crate::life::{Order, Person, Species};
use crate::math::*;
use crate::physics::bodies::Kind;
use crate::physics::craft::Refusal;
use crate::physics::train::Use;
use crate::physics::Cell;
use crate::rest::{self, Night, Vigil};
use crate::sim::{middle, volcano::SEEN, Effect, Sim};
use crate::survival::{self, Cause};
use crate::world::World;

/// Guests in a game, unless the server has other rules.
pub const GUESTS: usize = 8;
const HEIGHT: f32 = 1.8;
const EYE: f32 = 1.62;
/// A bit more than the reach of the game, for places that lag behind.
const REACH: f32 = 6.8;
/// Metres per second nobody exceeds on foot, falling is not counted.
const FAST: f32 = 18.0;
/// Messages per second, and how many may come at once.
const RATE: f32 = 90.0;
const BURST: f32 = 240.0;
/// Seconds between two commands of a guest.
const PAUSE: f32 = 0.3;
/// Seconds between two pictures of the scene.
const BEAT: f32 = 0.05;
/// Bytes waiting for a guest before pictures of the scene are left out, and
/// before the connection counts as dead.
const SLOW: usize = 128 * 1024;
const DEAD: usize = 8 * 1024 * 1024;

pub struct Guest {
    /// Number of the connection.
    pub link: usize,
    pub id: u32,
    pub name: Option<String>,
    pub pos: V3,
    /// Gliding place and way walked, for the picture of the host.
    pub shown: V3,
    pub stride: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub inventory: Inventory,
    /// The material in the hand.
    hand: block::Id,
    pub gear: crate::survival::Outfit,
    /// The bed to come back to after an accident.
    pub home: Option<Cell>,
    /// How often they have died, and whether they are dead just now.
    pub deaths: u32,
    pub dead: bool,
    /// The shared night as the guest knows it.
    night: (bool, Night),
    /// The name proven at the gate, if there is one.
    called: Option<String>,
    frames: Frames,
    pub out: Vec<u8>,
    /// Bytes the connection has not sent yet.
    pub waiting: usize,
    /// Set when the guest has to go.
    pub gone: Option<&'static str>,
    messages: f32,
    dig: f32,
    strike: f32,
    /// Until the next command.
    pause: f32,
    way: f32,
    silent: f32,
    bodies: Vec<u32>,
    /// Body and seat of a craft, as the guest knows it.
    ride: Option<(u32, V3)>,
    supplies: Option<[u16; block::KINDS]>,
    /// The story as the guest knows it.
    board: Option<Board>,
    /// The research as the guest knows it.
    research: Option<crate::research::Research>,
    /// Whether the guest sees a volcano smoke.
    smoke: bool,
}

/// What guests want from the story. The server only looks whether they may.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wish {
    /// Speak to somebody, who trades if the story has no use for them.
    Speak(u32),
    Choose(u8),
    Hush,
    Read(Cell),
    /// They want to use an engine whose fire box is cold.
    Stoke(u32),
    Angled(crate::angling::News),
}

/// What the host reads about guests.
pub enum Notice {
    Joined,
    Left,
    Said(String),
    Died(Cause),
}

/// Things of a guest who left, for the case of a return.
#[derive(Clone)]
pub struct Absent {
    pub name: String,
    pub pos: V3,
    pub counts: [u16; block::KINDS],
    pub home: Option<Cell>,
    pub deaths: u32,
    /// Left before coming back to life.
    pub dead: bool,
}

pub struct Server {
    pub guests: Vec<Guest>,
    pub absent: Vec<Absent>,
    pub survival: bool,
    pub day_seconds: u32,
    /// Most guests, whether they may write to each other, and a line for
    /// everybody who comes.
    pub room: usize,
    pub chat: bool,
    pub greeting: String,
    /// Name of the player at the hosting machine, None for a server alone.
    pub host: Option<String>,
    /// Name and what happened, for the host.
    pub news: Vec<(String, Notice)>,
    /// Commands of guests. Whoever has the door looks whether they may.
    pub asked: Vec<(u32, String)>,
    next: u32,
    beat: f32,
    hour_in: f32,
    /// Who lies in bed. `morning` is set when the night has passed.
    pub vigil: Vigil,
    pub morning: bool,
    /// Set while a story is played: what guests want from it, engines that
    /// are still broken, and whether the track wagon has been drawn.
    pub story: bool,
    pub wishes: Vec<(u32, Wish)>,
    pub cold: Vec<u32>,
    pub plan: bool,
    /// Changes of the ice the guests know of.
    ice: u32,
}

/// Somebody with their things, as the story sees them.
pub struct Member<'a> {
    pub who: u32,
    pub at: V3,
    pub inventory: &'a mut Inventory,
    pub home: Option<Cell>,
}

/// Number of the player at the hosting machine.
pub const HOST: u32 = 1;

/// Where a guest comes back to life: the own bed, else the first place.
fn wakes(home: &mut Option<Cell>, world: &mut World) -> V3 {
    if let Some([x, y, z]) = *home {
        world.ensure_chunks_around(x, z, 2);
        if block::item(world.get_block(x, y, z)) == block::BED {
            return [x as f32 + 0.5, y as f32 + 0.1, z as f32 + 0.5];
        }
        *home = None;
    }
    world.load_start();
    world.spawn().into()
}

fn weather(sim: &Sim) -> ToGuest {
    let w = &sim.weather;
    ToGuest::Weather { season: w.season, kind: w.kind, wet: w.wet, snow: w.snow, stage: w.stage }
}

/// Block edits clear stored rain. Always follow them with the host's levels,
/// including when undoing a guest's predicted edit.
fn rain(mut levels: impl Iterator<Item = (Cell, Option<f32>)>, mut send: impl FnMut(ToGuest)) {
    loop {
        let part: Vec<_> = levels.by_ref().take(EDITS).collect();
        if part.is_empty() {
            break;
        }
        send(ToGuest::Rain(part));
    }
}

fn correct(out: &mut Vec<u8>, world: &World, edits: Vec<(Cell, block::Id)>) {
    let levels: Vec<_> = edits.iter().filter_map(|(c, _)| {
        world.rain.stored.get(c).map(|&level| (*c, Some(level)))
    }).collect();
    out.extend(ToGuest::Edits(edits).encode());
    if !levels.is_empty() {
        out.extend(ToGuest::Rain(levels).encode());
    }
}

/// Holes and cracks, the date tells a guest the rest.
fn ice(sim: &Sim) -> ToGuest {
    ToGuest::Ice { holes: sim.world.ice.holes.clone(), strains: sim.world.ice.strains.clone(), breaks: sim.world.ice.breaks }
}

impl Guest {
    /// The name proven at the gate.
    pub fn proven(&self) -> Option<&str> {
        self.called.as_deref()
    }

    /// What is kept of somebody who is known by name.
    pub fn kept(&self) -> Option<Absent> {
        Some(Absent { name: self.name.clone()?, pos: self.pos, counts: self.inventory.counts_snapshot(), home: self.home, deaths: self.deaths, dead: self.dead })
    }
}

impl Server {
    pub fn new(survival: bool, day_seconds: u32, host: Option<String>) -> Self {
        Self {
            guests: Vec::new(),
            absent: Vec::new(),
            ice: 0,
            story: false,
            wishes: Vec::new(),
            cold: Vec::new(),
            plan: true,
            survival,
            day_seconds,
            room: GUESTS,
            chat: true,
            greeting: String::new(),
            host,
            news: Vec::new(),
            asked: Vec::new(),
            next: HOST + 1,
            beat: 0.0,
            hour_in: 0.0,
            vigil: Vigil::default(),
            morning: false,
        }
    }

    /// A connection opened. False if there is no room.
    pub fn open(&mut self, link: usize) -> bool {
        if self.guests.len() >= self.room {
            return false;
        }
        let id = self.next;
        self.next += 1;
        self.guests.push(Guest {
            link,
            id,
            name: None,
            pos: [0.0; 3],
            shown: [0.0; 3],
            stride: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            inventory: Inventory::new(),
            hand: block::AIR,
            gear: Default::default(),
            home: None,
            deaths: 0,
            dead: false,
            night: Default::default(),
            called: None,
            frames: Frames::default(),
            out: Vec::new(),
            waiting: 0,
            gone: None,
            messages: BURST,
            dig: 0.0,
            strike: 0.0,
            pause: 0.0,
            way: 4.0,
            silent: 0.0,
            bodies: Vec::new(),
            ride: None,
            supplies: None,
            board: None,
            research: None,
            smoke: false,
        });
        true
    }

    /// Somebody came through the gate under this name. An older connection
    /// of the same one makes room; its number comes out.
    pub fn enter(&mut self, link: usize, name: &str) -> Option<usize> {
        let old = self.guests.iter().find(|g| g.name.as_deref() == Some(name)).map(|g| g.link);
        if let Some(old) = old {
            self.close(old);
        }
        if self.open(link) {
            if let Some(g) = self.guests.last_mut() {
                g.called = Some(String::from(name));
            }
        }
        old
    }

    /// Somebody by the name everybody sees.
    pub fn find(&self, name: &str) -> Option<&Guest> {
        self.guests.iter().find(|g| g.name.as_deref().is_some_and(|n| super::access::same(n, name)))
    }

    /// Put a guest somewhere else.
    pub fn send_to(&mut self, who: u32, to: V3) {
        let Some(guest) = self.guests.iter_mut().find(|g| g.id == who) else { return };
        (guest.pos, guest.shown) = (to, to);
        guest.out.extend(ToGuest::Teleport(to).encode());
    }

    /// Tell everybody the hour and the weather with the next step.
    pub fn hurry(&mut self) {
        self.hour_in = 0.0;
    }

    /// End the visit of somebody. False if nobody is there by that name.
    pub fn dismiss(&mut self, name: &str, why: &'static str) -> bool {
        let same = |a: &str| a.chars().flat_map(char::to_lowercase).eq(name.chars().flat_map(char::to_lowercase));
        let guest = self.guests.iter_mut().find(|g| g.name.as_deref().is_some_and(same));
        guest.map(|g| g.gone = Some(why)).is_some()
    }

    /// The connection is over.
    pub fn close(&mut self, link: usize) {
        let Some(at) = self.guests.iter().position(|g| g.link == link) else { return };
        let guest = self.guests.swap_remove(at);
        let Some(kept) = guest.kept() else { return };
        let name = kept.name.clone();
        self.absent.retain(|a| a.name != name);
        self.absent.push(kept);
        self.tell(&ToGuest::Left(guest.id), 0);
        self.news.push((name, Notice::Left));
    }

    /// Everybody who plays the story as a guest.
    pub fn crew(&mut self) -> impl Iterator<Item = Member<'_>> {
        self.guests.iter_mut().filter(|g| g.name.is_some()).map(|g| Member { who: g.id, at: g.pos, inventory: &mut g.inventory, home: g.home })
    }

    /// Somebody of a village and a guest trade.
    pub fn trade(&mut self, who: u32, with: u32, sim: &mut Sim) {
        let Some(guest) = self.guests.iter_mut().find(|g| g.id == who) else { return };
        let inventory = &mut guest.inventory;
        let Some(speech) = sim.life.talk(with, who, |id| inventory.count(id)) else { return };
        if speech.thanks {
            inventory.trade(speech.favour.want, speech.favour.give);
        }
        guest.out.extend(ToGuest::Speech(speech).encode());
        if let Some(chart) = sim.told_way(who, &speech, crate::math::cell(guest.pos)) {
            guest.out.extend(ToGuest::Found(crate::land::hoard::Found { goods: Vec::new(), chart: Some(chart) }).encode());
        }
    }

    /// Something of the story for one player, or for everybody.
    pub fn cue(&mut self, to: Option<u32>, cue: &Cue) {
        let bytes = ToGuest::Cue(cue.clone()).encode();
        for g in self.guests.iter_mut().filter(|g| g.name.is_some() && to.is_none_or(|to| to == g.id)) {
            g.out.extend_from_slice(&bytes);
        }
    }

    /// Guests who have not seen anything of the story yet.
    pub fn fresh(&self, who: u32) -> bool {
        self.guests.iter().any(|g| g.id == who && g.board.is_none())
    }

    /// Show a guest how the story stands, if that has changed.
    pub fn show(&mut self, who: u32, board: Board) {
        let Some(g) = self.guests.iter_mut().find(|g| g.id == who) else { return };
        if g.board.as_ref() != Some(&board) {
            g.out.extend(ToGuest::Story(board.clone()).encode());
            g.board = Some(board);
        }
    }

    /// Guests in protective suits.
    pub fn shielded(&self) -> impl Iterator<Item = u32> + '_ {
        self.guests.iter().filter(|g| g.gear == crate::survival::Outfit::Suit).map(|g| g.id)
    }

    /// Guests in armour of chitin.
    pub fn armoured(&self) -> impl Iterator<Item = u32> + '_ {
        self.guests.iter().filter(|g| g.gear == crate::survival::Outfit::Chitin && g.inventory.count(block::ARMOUR) > 0).map(|g| g.id)
    }

    /// Everybody who plays as a guest.
    /// Whether somebody lies in bed, and how the night goes.
    pub fn night(&self, who: u32) -> (bool, Night) {
        let present = self.host.is_some() as usize + self.guests.iter().filter(|g| g.name.is_some()).count();
        (self.vigil.bed(who).is_some(), self.vigil.night(present))
    }

    pub fn people(&self) -> impl Iterator<Item = Person> + '_ {
        self.guests.iter().filter(|g| g.name.is_some()).map(|g| Person {
            id: g.id,
            pos: g.pos,
            ahead: turned(g.yaw),
            hand: if g.inventory.count(g.hand) > 0 { g.hand } else { block::AIR },
            mortal: self.survival && !g.dead,
        })
    }

    fn tell(&mut self, message: &ToGuest, except: u32) {
        let bytes = message.encode();
        for g in self.guests.iter_mut().filter(|g| g.name.is_some() && g.id != except) {
            g.out.extend_from_slice(&bytes);
        }
    }

    pub fn say(&mut self, from: &str, text: &str) {
        self.tell(&ToGuest::Chat { from: String::from(from), text: String::from(text) }, 0);
    }

    /// Everybody but the dead one reads who has died, and of what.
    pub fn died(&mut self, who: u32, name: &str, cause: Cause) {
        self.tell(&ToGuest::Died { name: String::from(name), cause }, who);
    }

    /// Bytes from a connection.
    pub fn receive(&mut self, link: usize, bytes: &[u8], sim: &mut Sim, hour: f32) -> Vec<Effect> {
        let mut effects = Vec::new();
        let Some(at) = self.guests.iter().position(|g| g.link == link) else { return effects };
        self.guests[at].frames.push(bytes);
        self.guests[at].silent = 0.0;
        while self.guests[at].gone.is_none() {
            let guest = &mut self.guests[at];
            let frame = match guest.frames.next(GUEST_FRAME) {
                Ok(Some(frame)) => frame,
                Ok(None) => break,
                Err(()) => {
                    guest.gone = Some("malformed data");
                    break;
                }
            };
            guest.messages -= 1.0;
            if guest.messages < 0.0 {
                guest.gone = Some("too many messages");
                break;
            }
            let Some(message) = ToServer::decode(&frame) else {
                guest.gone = Some("malformed data");
                break;
            };
            self.obey(at, message, sim, hour, &mut effects);
        }
        effects
    }

    fn obey(&mut self, at: usize, message: ToServer, sim: &mut Sim, hour: f32, effects: &mut Vec<Effect>) {
        if self.guests[at].name.is_none() {
            // Nothing counts before the greeting.
            match message {
                ToServer::Hello { name } => self.greet(at, &name, sim, hour),
                _ => self.guests[at].gone = Some("no greeting"),
            }
            return;
        }
        let guest = &mut self.guests[at];
        let eye = add(guest.pos, [0.0, EYE, 0.0]);
        let near = |c: Cell| length(sub(middle(c), eye)) <= REACH;
        match message {
            ToServer::Hello { .. } => guest.gone = Some("second greeting"),
            ToServer::Move { pos, yaw, pitch } => {
                let step = sub(pos, guest.pos);
                let way = sqrt(step[0] * step[0] + step[2] * step[2]) + step[1].max(0.0) * 0.6;
                let inside = |p: V3| {
                    [0.4, 1.4].iter().any(|h| {
                        let [x, y, z] = cell(add(p, [0.0, *h, 0.0]));
                        crate::relief::blocks(&sim.world, x, y, z)
                    })
                };
                // Who got buried may dig and walk out.
                let wall = inside(pos) && !inside(guest.pos);
                guest.yaw = yaw;
                guest.pitch = pitch;
                // On a craft the place comes from there.
                if guest.ride.is_some() {
                    return;
                }
                if way > guest.way || wall || !(-20.0..400.0).contains(&pos[1]) {
                    guest.out.extend(ToGuest::Teleport(guest.pos).encode());
                } else {
                    guest.way -= way;
                    guest.pos = pos;
                }
            }
            ToServer::Break(c) => {
                let id = sim.world.get_block(c[0], c[1], c[2]);
                let tool = guest.inventory.tool();
                let time = sim.world.ice_time(c, tool == block::ToolKind::Pick).or_else(|| block::break_time_seconds(id, tool));
                match time.filter(|t| near(c) && (id == block::SUNFLOWER || !sim.world.keeps(c)) && guest.dig >= t * 0.75) {
                    Some(time) => {
                        guest.dig -= time * 0.75;
                        let from = guest.pos;
                        sim.dig_as(guest.id, c, from);
                    }
                    // The guest has already taken it away, show the truth.
                    None => correct(&mut guest.out, &sim.world, alloc::vec![(c, id)]),
                }
            }
            ToServer::Place(c, id) => {
                let from = guest.pos;
                let holds = crate::physics::SIDES.iter().any(|s| {
                    let [x, y, z] = crate::physics::step(c, *s);
                    sim.world.is_solid(x, y, z)
                });
                let has = guest.inventory.count(id) > 0;
                let taken = self.guests.iter().any(|g| {
                    g.name.is_some() && survival::overlaps_player((g.pos[0], g.pos[1], g.pos[2]), 0.6, HEIGHT, (c[0], c[1], c[2]))
                });
                let cells = crate::sim::pieces(&sim.world, id, c, from);
                let guest = &mut self.guests[at];
                if near(c) && holds && has && !taken && sim.put_as(guest.id, c, id, from, turned(guest.yaw)) {
                    guest.inventory.spend(id);
                } else {
                    if block::is_vehicle(id) {
                        guest.out.extend(ToGuest::Cannot(Refusal::NoRails).encode());
                    }
                    let cells = cells.map_or(alloc::vec![c], |all| all.into_iter().map(|(c, _)| c).collect());
                    let real = cells.into_iter().map(|c| (c, sim.world.get_block(c[0], c[1], c[2]))).collect();
                    correct(&mut guest.out, &sim.world, real);
                    guest.supplies = None;
                }
            }
            ToServer::Hit(id) => {
                let from = guest.pos;
                let target = sim.life.creatures.iter().find(|c| c.id == id);
                // Nobody beats the helper or the spider of somebody.
                let fair = target.is_some_and(|c| !matches!(c.species, Species::Helper | Species::Villager) && !c.is_tame() && length(sub(c.pos, from)) < REACH);
                if fair && guest.strike <= 0.0 {
                    guest.strike = 0.3;
                    effects.extend(sim.slap(id, 9.0, from));
                }
            }
            ToServer::Order { helper, order } => {
                let own = guest.id;
                if let Some(c) = sim.life.creatures.iter_mut().find(|c| c.id == helper && c.master == own) {
                    c.order(order);
                }
            }
            ToServer::CallHelper => {
                let (id, pos) = (guest.id, guest.pos);
                sim.life.call_helper(id, pos);
            }
            ToServer::Died(cause) => {
                if self.survival && !guest.dead {
                    guest.dead = true;
                    guest.deaths = guest.deaths.saturating_add(1);
                    let (id, name) = (guest.id, guest.name.clone().unwrap_or_default());
                    sim.leave(id);
                    self.vigil.up(id);
                    self.died(id, &name, cause);
                    self.news.push((name, Notice::Died(cause)));
                }
            }
            ToServer::Rescue => {
                sim.life.spare(guest.id);
                guest.dead = false;
                guest.pos = wakes(&mut guest.home, &mut sim.world);
                guest.shown = guest.pos;
                guest.out.extend(ToGuest::Teleport(guest.pos).encode());
            }
            ToServer::Bed(c) => {
                if let Some(bed) = near(c).then(|| crate::sim::beds::of(&sim.world, c)).flatten() {
                    guest.home = Some(bed);
                    if rest::dark(hour) {
                        self.vigil.lie(guest.id, bed);
                    }
                }
            }
            ToServer::Rise => self.vigil.up(guest.id),
            ToServer::Touch(_) if sim.ride_lift(guest.pos, guest.pitch).is_some() => {}
            ToServer::Touch(c) if near(c) && sim.sit(guest.id, c) => {}
            ToServer::Touch(c) => {
                let hand = guest.hand;
                let used = (near(c) && guest.inventory.count(hand) > 0).then(|| sim.tend(c, hand)).flatten();
                if used == Some(true) {
                    guest.inventory.spend(hand);
                    if let Some(id) = crate::fire::bucket::left(hand) {
                        guest.inventory.gain(id, 1);
                        guest.hand = id;
                    }
                }
                if near(c) && used.is_none() {
                    let coal = sim.stoke(c, guest.inventory.count(block::COAL_ORE));
                    (0..coal).for_each(|_| {
                        guest.inventory.spend(block::COAL_ORE);
                    });
                    sim.touch(c);
                    sim.machines.lifts.call(c);
                    if let Some(found) = sim.open_chest(guest.id, c) {
                        found.goods.iter().for_each(|&(id, n)| guest.inventory.gain(id, n));
                        guest.out.extend(ToGuest::Found(found).encode());
                    }
                }
            }
            ToServer::Board([x, y, z]) => {
                if near([x, y, z]) && guest.ride.is_none() && sim.world.get_block(x, y, z) == block::HELM {
                    if let Err(why) = sim.board(guest.id, [x, y, z], turned(guest.yaw)) {
                        guest.out.extend(ToGuest::Cannot(why).encode());
                    }
                }
            }
            ToServer::Join { body, on } => {
                let close = sim.bodies.bodies.iter().any(|b| b.id == body && length(sub(b.place(on), eye)) < REACH + 1.0);
                if close && guest.ride.is_none() {
                    sim.bodies.join(guest.id, body, on);
                }
            }
            ToServer::Leave => sim.leave(guest.id),
            ToServer::Steer(wish) => sim.steer(guest.id, wish.map(|v| v as f32)),
            ToServer::Call(call) => sim.rails.call(guest.id, call),
            ToServer::Handle { car, with } => {
                if !sim.rails.seen.iter().any(|s| s.id == car && length(sub(s.pos, eye)) < REACH + 1.5) {
                    return;
                }
                if self.cold.contains(&car) {
                    self.wishes.push((guest.id, Wish::Stoke(car)));
                    return;
                }
                match sim.rails.handle(guest.id, car, with, guest.inventory.count(with)) {
                    Use::Taken(id, n) => (0..n).for_each(|_| {
                        guest.inventory.spend(id);
                    }),
                    Use::Given(id, n) => (0..n).for_each(|_| {
                        guest.inventory.add_block(id);
                    }),
                    Use::Boarded | Use::Nothing => {}
                }
            }
            ToServer::Gear(outfit) => guest.gear = if outfit.item().is_none_or(|id| guest.inventory.count(id) > 0) { outfit } else { Default::default() },
            ToServer::Hand(id) => guest.hand = id,
            ToServer::Care { animal, with } => {
                let close = sim.life.creatures.iter().any(|c| c.id == animal && length(sub(c.pos, guest.pos)) < REACH);
                let has = with == block::AIR || guest.inventory.count(with) > 0;
                if let Some((_, spent, given)) = (close && has).then(|| sim.life.care(animal, guest.id, with)).flatten() {
                    if let Some(id) = spent {
                        guest.inventory.spend(id);
                    }
                    if let Some((id, n)) = given {
                        (0..n).for_each(|_| {
                            guest.inventory.add_block(id);
                        });
                    }
                    guest.supplies = None;
                }
            }
            ToServer::Moor(c) => {
                if near(c) && block::item(sim.world.get_block(c[0], c[1], c[2])) == block::FENCE {
                    sim.life.moor(guest.id, c);
                }
            }
            ToServer::Toss(id, look) => {
                if block::is_collectible(id) && guest.inventory.spend(id) {
                    sim.bodies.toss(id, eye, normalize(look));
                    guest.supplies = None;
                }
            }
            ToServer::Eat(id) => {
                if survival::food(id).is_some() {
                    guest.inventory.spend(id);
                    guest.supplies = None;
                }
            }
            ToServer::Cast(look) => {
                if sim.sits(guest.id) {
                    sim.toss(guest.id);
                } else if guest.hand == block::ROD && guest.inventory.count(block::ROD) > 0 && guest.ride.is_none() {
                    sim.angling.cast(&sim.world, guest.id, guest.pos, normalize(look));
                }
            }
            ToServer::Work(c, deed) => {
                use crate::lab::Deed;
                let has = !matches!(deed, Deed::Add(id) if guest.inventory.count(id) == 0);
                if let Some(given) = (near(c) && has).then(|| sim.labs.work(&sim.world, c, deed)).flatten() {
                    if let Deed::Add(id) = deed {
                        guest.inventory.spend(id);
                    }
                    sim.science.took(&given);
                    for (id, count) in given {
                        (0..count).for_each(|_| {
                            guest.inventory.add_block(id);
                        });
                    }
                }
            }
            ToServer::Study(c, topic) => {
                if near(c) && sim.world.get_block(c[0], c[1], c[2]) == block::DESK {
                    crate::research::study(&mut sim.science.research, topic, &mut guest.inventory);
                    guest.supplies = None;
                }
            }
            ToServer::Rods(c, wish) => {
                if let Some(core) = (near(c) && sim.world.get_block(c[0], c[1], c[2]) == block::PANEL).then(|| sim.reactors.of(c)).flatten() {
                    sim.reactors.rods(core, wish as f32 / 100.0);
                }
            }
            ToServer::Ring(c, wish) => {
                if let Some(heart) = (near(c) && sim.world.get_block(c[0], c[1], c[2]) == block::CONSOLE).then(|| sim.rings.of(c)).flatten() {
                    let [field, gas, heating] = wish.map(|w| w as f32 / 100.0);
                    sim.rings.ask(heart, crate::tokamak::Wish { field, gas, heating });
                }
            }
            ToServer::Draw => {
                if guest.hand == block::BOW && guest.inventory.count(block::BOW) > 0 && guest.inventory.count(block::ARROW) > 0 && guest.ride.is_none() {
                    sim.archery.draw(guest.id);
                }
            }
            ToServer::Loose(look) => match look {
                Some(look) if sim.archery.loose(guest.id, eye, look) => {
                    guest.inventory.spend(block::ARROW);
                }
                _ => sim.archery.relax(guest.id),
            },
            ToServer::Reel(on) => {
                if let Some(news) = sim.angling.reel(guest.id, on) {
                    guest.out.extend(ToGuest::Angled(news).encode());
                    if self.story {
                        self.wishes.push((guest.id, Wish::Angled(news)));
                    }
                }
            }
            ToServer::Unrail(car) if self.cold.contains(&car) => self.wishes.push((guest.id, Wish::Stoke(car))),
            ToServer::Unrail(car) => {
                if sim.rails.seen.iter().any(|s| s.id == car && length(sub(s.pos, eye)) < REACH + 1.5) {
                    for (id, n) in sim.rails.take(car).unwrap_or_default() {
                        (0..n).for_each(|_| {
                            guest.inventory.add_block(id);
                        });
                    }
                }
            }
            ToServer::Talk(id) => {
                let near = sim.life.creatures.iter().any(|c| c.id == id && length(sub(c.pos, guest.pos)) < REACH);
                let who = guest.id;
                match near {
                    true if self.story => self.wishes.push((who, Wish::Speak(id))),
                    true => self.trade(who, id, sim),
                    false => {}
                }
            }
            ToServer::Choose(way) => self.wishes.extend(self.story.then_some((guest.id, Wish::Choose(way)))),
            ToServer::Hush => self.wishes.extend(self.story.then_some((guest.id, Wish::Hush))),
            ToServer::Read(c) => {
                let may = self.story && near(c) && sim.world.get_block(c[0], c[1], c[2]) == block::JOURNAL;
                self.wishes.extend(may.then_some((guest.id, Wish::Read(c))));
            }
            ToServer::Craft(n) => {
                let bench = crate::inventory::bench_near(&sim.world, guest.pos);
                guest.inventory.craft(n as usize, bench, sim.science.research.known | if self.plan { crate::inventory::PLAN } else { 0 });
                guest.supplies = None;
            }
            ToServer::Command(text) => {
                // A command may cost more than a step.
                if guest.pause <= 0.0 {
                    guest.pause = PAUSE;
                    self.asked.push((guest.id, text));
                }
            }
            ToServer::Chat(text) => {
                let text = String::from(text.trim());
                if self.chat && !text.is_empty() {
                    let name = guest.name.clone().unwrap_or_default();
                    self.say(&name, &text);
                    self.news.push((name, Notice::Said(text)));
                }
            }
        }
    }

    /// Free ground near the starting point, so nobody stands in somebody.
    fn beside(&self, start: V3, world: &World) -> V3 {
        let taken = |p: V3| self.guests.iter().any(|g| g.name.is_some() && length(sub(g.pos, p)) < 1.3);
        let [x, y, z] = cell(start);
        for r in 0i32..4 {
            for (dx, dz) in (-r..=r).flat_map(|dx| (-r..=r).map(move |dz| (dx, dz))) {
                for y in [y, y + 1, y - 1] {
                    let at = [start[0] + dx as f32, y as f32, start[2] + dz as f32];
                    let id = |up| world.get_block(x + dx, y + up, z + dz);
                    if block::is_solid(id(-1)) && id(0) == block::AIR && id(1) == block::AIR && !taken(at) {
                        return at;
                    }
                }
            }
        }
        start
    }

    fn greet(&mut self, at: usize, wanted: &str, sim: &mut Sim, hour: f32) {
        // Whatever the guest says, its name was proven before.
        let called = self.guests[at].called.clone();
        let wanted = called.as_deref().unwrap_or(wanted);
        let mut name: String = wanted.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.')).collect();
        name = String::from(name.trim());
        if name.is_empty() {
            name = String::from("Guest");
        }
        let used = |name: &str| {
            self.host.as_deref() == Some(name) || self.guests.iter().any(|g| g.name.as_deref() == Some(name))
        };
        if used(&name) {
            let base = String::from(clip(&name, NAME - 3));
            name = (2..).map(|n| alloc::format!("{} {}", base, n)).find(|n| !used(n)).unwrap_or(base);
        }
        let (x, y, z) = sim.world.spawn();
        let mut pos = self.beside([x, y, z], &sim.world);
        let guest = &mut self.guests[at];
        match self.absent.iter().find(|a| a.name == name) {
            Some(old) => {
                guest.home = old.home;
                guest.deaths = old.deaths;
                pos = if old.dead { wakes(&mut guest.home, &mut sim.world) } else { old.pos };
                guest.inventory.receive(&old.counts);
            }
            None if !self.survival => {
                let mut full = [0; block::KINDS];
                for id in crate::inventory::MATERIALS {
                    full[id as usize] = 64;
                }
                guest.inventory.receive(&full);
            }
            None => {}
        }
        guest.pos = pos;
        guest.shown = pos;
        guest.name = Some(name.clone());
        sim.life.meet(guest.id, &name);
        let id = guest.id;
        let mut out = Vec::new();
        for part in sim.world.lines.kept.rows().chunks(EDITS) {
            out.extend(ToGuest::Kept(part.to_vec()).encode());
        }
        for part in sim.world.lines.trodden.rows().chunks(EDITS) {
            out.extend(ToGuest::Trodden(part.to_vec()).encode());
        }
        for part in sim.world.city_rows().chunks(EDITS) {
            out.extend(ToGuest::Cities(part.to_vec()).encode());
        }
        let welcome = ToGuest::Welcome {
            id,
            seed: sim.world.seed,
            land: sim.world.land,
            lake: sim.world.lake(),
            survival: self.survival,
            spawn: pos,
            day_seconds: self.day_seconds,
            hour,
        };
        out.extend(welcome.encode());
        let edits: Vec<(Cell, block::Id)> = sim.world.modifications.iter().map(|(&(x, y, z), &id)| ([x, y, z], id)).collect();
        for part in edits.chunks(EDITS) {
            out.extend(ToGuest::Edits(part.to_vec()).encode());
        }
        rain(sim.world.rain.stored.iter().map(|(&c, &v)| (c, Some(v))), |m| out.extend(m.encode()));
        if let Some(host) = &self.host {
            out.extend(ToGuest::Joined { id: HOST, name: host.clone() }.encode());
        }
        for other in self.guests.iter().filter(|g| g.id != id) {
            if let Some(name) = &other.name {
                out.extend(ToGuest::Joined { id: other.id, name: name.clone() }.encode());
            }
        }
        if self.guests[at].deaths > 0 {
            out.extend(ToGuest::Deaths(self.guests[at].deaths).encode());
        }
        out.extend(weather(sim).encode());
        out.extend(ice(sim).encode());
        if !self.greeting.is_empty() {
            out.extend(ToGuest::Chat { from: String::new(), text: self.greeting.clone() }.encode());
        }
        self.guests[at].out.extend(out);
        self.tell(&ToGuest::Joined { id, name: name.clone() }, id);
        self.news.push((name, Notice::Joined));
    }

    /// Pass on what a step of the world did, and show the scene.
    pub fn step(&mut self, sim: &mut Sim, effects: &[Effect], host: Option<Look>, hour: f32, dt: f32) {
        let edits = core::mem::take(&mut sim.world.journal);
        for part in edits.chunks(EDITS) {
            self.tell(&ToGuest::Edits(part.to_vec()), 0);
        }
        for part in core::mem::take(&mut sim.world.sites.news).chunks(EDITS) {
            self.tell(&ToGuest::Cities(part.to_vec()), 0);
        }
        let changed = core::mem::take(&mut sim.world.rain.changed);
        rain(changed.into_iter().map(|c| (c, sim.world.rain.stored.get(&c).copied())), |m| self.tell(&m, 0));
        if core::mem::replace(&mut self.ice, sim.world.ice.changes) != sim.world.ice.changes {
            self.tell(&ice(sim), 0);
        }
        for (id, pos, count) in sim.bodies.bursts.drain(..) {
            self.tell(&ToGuest::Burst { id, pos, count: count.min(40) as u8 }, 0);
        }
        // Helpers leave with their masters, spiders wait for them.
        sim.life.part(|id| self.guests.iter().any(|g| g.id == id));
        sim.life.lore.helpers.retain(|&master, _| master == HOST || self.guests.iter().any(|g| g.id == master));
        sim.charts.retain(|&who, _| who == HOST || self.guests.iter().any(|g| g.id == who));
        sim.life.creatures.retain(|c| c.species != Species::Helper || c.master == HOST || self.guests.iter().any(|g| g.id == c.master));
        for guest in &mut self.guests {
            match sim.riding(guest.id) {
                Some((body, seat)) => {
                    guest.pos = sim.seat(body, seat).map_or(guest.pos, |s| s.0);
                    if guest.ride.replace((body, seat)) != Some((body, seat)) {
                        guest.out.extend(ToGuest::Ride { body, seat }.encode());
                    }
                }
                None if guest.ride.take().is_some() => {
                    guest.pos = crate::physics::hull::alight(&sim.world, &sim.rails.seen, guest.pos);
                    guest.out.extend(ToGuest::Ride { body: 0, seat: [0.0; 3] }.encode());
                    guest.out.extend(ToGuest::Teleport(guest.pos).encode());
                }
                None => {}
            }
            let way = scale(sub(guest.pos, guest.shown), if length(sub(guest.pos, guest.shown)) > 6.0 { 1.0 } else { (dt * 16.0).min(1.0) });
            guest.shown = add(guest.shown, way);
            guest.stride += sqrt(way[0] * way[0] + way[2] * way[2]);
            guest.messages = (guest.messages + RATE * dt).min(BURST);
            guest.dig = (guest.dig + dt).min(2.5);
            guest.way = (guest.way + FAST * dt).min(FAST);
            guest.strike -= dt;
            guest.pause -= dt;
            guest.silent += dt;
            if guest.silent > 15.0 {
                guest.gone = Some("no answer");
            }
            if guest.out.len() + guest.waiting > DEAD {
                guest.gone = Some("too slow");
            }
            if guest.name.is_none() {
                continue;
            }
            let inventory = &mut guest.inventory;
            if !guest.dead {
                sim.bodies.collect(guest.pos, dt, |id| inventory.add_block(id));
            }
            for effect in effects {
                match *effect {
                    Effect::Strike { person, damage, from, cause } if person == guest.id => {
                        guest.out.extend(ToGuest::Strike { damage, from, cause }.encode());
                    }
                    Effect::Give { person, id, count } if person == guest.id => {
                        for _ in 0..count {
                            guest.inventory.add_block(id);
                        }
                    }
                    Effect::Ask { helper, person, id, count } if person == guest.id => {
                        let count = guest.inventory.hand_out(id, count);
                        sim.life.supply(helper, id, count);
                    }
                    Effect::Word { person, word } if person == guest.id => {
                        guest.out.extend(ToGuest::Word(word).encode());
                    }
                    Effect::Angled { person, news } if person == guest.id => {
                        if self.story {
                            self.wishes.push((person, Wish::Angled(news)));
                        }
                        guest.out.extend(ToGuest::Angled(news).encode());
                    }
                    Effect::Impact(hit) if hit.speed > 5.0 && length(sub(hit.pos, add(guest.pos, [0.0, 0.9, 0.0]))) < 1.4 => {
                        guest.out.extend(ToGuest::Strike { damage: hit.speed * 1.5, from: hit.pos, cause: Cause::Debris }.encode());
                    }
                    _ => {}
                }
            }
            let counts = guest.inventory.counts_snapshot();
            if guest.supplies != Some(counts) {
                guest.supplies = Some(counts);
                guest.out.extend(ToGuest::Supplies(counts).encode());
            }
        }
        // Whoever is hurt wakes up.
        for effect in effects {
            if let Effect::Strike { person, .. } = *effect {
                self.vigil.up(person);
            }
        }
        let present: Vec<u32> = host.iter().map(|h| h.id).chain(self.guests.iter().filter(|g| g.name.is_some()).map(|g| g.id)).collect();
        let stands = |[x, y, z]: Cell| !sim.world.is_loaded(x, z) || block::item(sim.world.get_block(x, y, z)) == block::BED;
        if self.vigil.step(&present, rest::dark(hour), stands, dt) {
            self.morning = true;
            self.hour_in = 5.0;
            self.tell(&ToGuest::Hour(rest::MORNING), 0);
        }
        let night = self.vigil.night(present.len());
        for guest in self.guests.iter_mut().filter(|g| g.name.is_some()) {
            let now = (self.vigil.bed(guest.id).is_some(), night);
            if guest.night != now {
                guest.night = now;
                guest.out.extend(ToGuest::Night { lies: now.0, night }.encode());
            }
        }
        self.hour_in -= dt;
        if self.hour_in <= 0.0 {
            self.hour_in = 5.0;
            self.tell(&ToGuest::Hour(hour), 0);
            self.tell(&weather(sim), 0);
        }
        self.beat -= dt;
        if self.beat > 0.0 || self.guests.is_empty() {
            return;
        }
        self.beat = BEAT;
        let everybody: Vec<Look> = host
            .into_iter()
            .chain(self.guests.iter().filter(|g| g.name.is_some()).map(|g| Look { id: g.id, pos: g.pos, yaw: g.yaw, pitch: g.pitch, gear: g.gear, bed: self.vigil.bed(g.id) }))
            .collect();
        for guest in &mut self.guests {
            if guest.name.is_some() && guest.out.len() + guest.waiting < SLOW {
                show(guest, sim, &everybody);
            }
        }
    }
}

/// Direction of a view, level.
pub fn turned(yaw: f32) -> V3 {
    let (s, c) = sin_cos(yaw);
    [s, 0.0, -c]
}

fn packed(turn: &Turn) -> [i8; 6] {
    let [x, y, _] = turn.0;
    [x[0], x[1], x[2], y[0], y[1], y[2]].map(|v| (v * 127.0) as i8)
}

fn show(guest: &mut Guest, sim: &Sim, everybody: &[Look]) {
    let near = |p: V3, far: f32| length(sub(p, guest.pos)) < far;
    let mut out = Vec::new();
    let people = everybody.iter().filter(|p| p.id != guest.id && near(p.pos, 200.0)).cloned().collect();
    out.extend(ToGuest::People(people).encode());
    let beasts = sim.life.creatures.iter().filter(|c| near(c.pos, 90.0)).map(|c| Beast {
        id: c.id,
        species: c.species,
        pos: c.pos,
        ahead: c.ahead,
        stride: c.stride,
        // Zero is dead.
        health: if c.health > 0.0 { (c.health / c.whole() * 255.0).clamp(1.0, 255.0) as u8 } else { 0 },
        hurt: c.hurt < 0.25,
        master: c.master,
        order: c.order,
        farm: c.farm,
        nature: c.nature.to_u16(),
    });
    out.extend(ToGuest::Beasts(beasts.collect()).encode());
    let fishes = sim.angling.shoal.fish.iter().filter(|f| near(f.pos, 46.0));
    let fishes = fishes.map(|f| Swimmer { id: f.id, kind: f.kind, weight: f.weight, pos: f.pos, vel: f.vel });
    out.extend(ToGuest::Fishes(fishes.take(crate::physics::train::MOST).collect()).encode());
    let lifts: Vec<_> = sim.machines.lifts.heights().into_iter().filter(|(c, h)| near([c[0] as f32, guest.pos[1].clamp(c[1] as f32, c[1] as f32 + h + 1.0), c[2] as f32], 90.0)).take(64).collect();
    if !lifts.is_empty() {
        out.extend(ToGuest::Lifts(lifts).encode());
    }
    let lines = sim.angling.lines.iter().filter(|l| near(l.float, 90.0));
    out.extend(ToGuest::Lines(lines.map(|l| (l.person, l.float, l.state, (l.strain * 255.0).clamp(0.0, 255.0) as u8)).collect()).encode());
    let arrows = sim.archery.arrows.iter().filter(|a| near(a.pos, 100.0)).copied().collect();
    let draws = sim.archery.draws.iter().filter(|d| d.0 != guest.id).take(32).map(|d| (d.0, (sim.archery.pull(d.0) * 255.0) as u8)).collect();
    out.extend(ToGuest::Arrows { arrows, draws }.encode());
    let by = |c: &Cell| near(crate::sim::middle(*c), 90.0);
    let vessels = sim.labs.vessels.iter().filter(|(c, _)| by(c)).take(64).map(|(c, v)| (*c, v.clone())).collect();
    let acid = sim.uses.acid.iter().map(|a| a.0).filter(|c| by(c)).take(64).collect();
    out.extend(ToGuest::Labs { vessels, acid }.encode());
    if guest.research != Some(sim.science.research) {
        guest.research = Some(sim.science.research);
        out.extend(ToGuest::Research(sim.science.research).encode());
    }
    out.extend(ToGuest::Plants(sim.reactors.units.iter().filter(|(c, _)| by(c)).take(16).map(|(c, u)| (*c, u.clone())).collect()).encode());
    out.extend(ToGuest::Boilers(sim.boilers.units.iter().filter(|(c, _)| by(c)).take(16).map(|(c, u)| (*c, *u)).collect()).encode());
    out.extend(ToGuest::Rings(sim.rings.units.iter().filter(|(c, _)| by(c)).take(16).map(|(c, u)| (*c, u.clone())).collect()).encode());
    let awake = sim.volcanoes.awake.iter().filter(|a| a.of.far(floor(guest.pos[0]), floor(guest.pos[2])) < SEEN).take(16);
    let awake: Vec<_> = awake.map(|a| ([a.of.pos[0], a.of.pos[2]], a.age)).collect();
    if !awake.is_empty() || guest.smoke {
        guest.smoke = !awake.is_empty();
        out.extend(ToGuest::Volcanoes(awake).encode());
    }
    let flames = ToGuest::Flames {
        fire: sim.fire.flames.iter().filter(|(c, _)| by(c)).map(|(c, f)| (*c, (f.size() * 255.0) as u8)).collect(),
        spits: sim.hearths.spits.iter().filter(|(c, _)| by(c)).take(64).map(|(c, (id, done))| (*c, *id, (done.min(1.0) * 255.0) as u8)).collect(),
    };
    out.extend(flames.encode());
    let things = sim.bodies.cubes.iter().filter(|c| c.kind != Kind::Chip && near(c.pos, 64.0)).map(|c| Thing {
        key: c.key,
        item: c.kind == Kind::Item,
        id: c.id,
        pos: c.pos,
        turn: packed(&c.turn),
    });
    out.extend(ToGuest::Things(things.collect()).encode());
    let mut poses = Vec::new();
    for body in sim.bodies.bodies.iter().filter(|b| near(add(b.pivot, b.moved), 120.0)) {
        if !guest.bodies.contains(&body.id) {
            out.extend(ToGuest::Body { id: body.id, pivot: body.pivot, tips: body.tips, parts: body.parts.clone() }.encode());
        }
        poses.push(Pose { id: body.id, moved: body.moved, turn: packed(&body.turn) });
    }
    guest.bodies = poses.iter().map(|p| p.id).collect();
    out.extend(ToGuest::Poses(poses).encode());
    let cars = sim.rails.seen.iter().filter(|s| near(s.pos, 160.0)).map(|s| Car { turn: packed(&s.turn), seen: s.clone() });
    out.extend(ToGuest::Cars(cars.collect()).encode());
    guest.out.extend(out);
}

impl crate::life::Life {
    /// The helper of a player comes, or a new one if there is none.
    pub fn call_helper(&mut self, master: u32, pos: V3) {
        if let Some(c) = self.creatures.iter_mut().find(|c| c.species == Species::Helper && c.master == master) {
            c.pos = pos;
            c.order(Order::Follow);
            return;
        }
        self.add(Species::Helper, pos).master = master;
    }
}
