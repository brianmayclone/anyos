//! Alone, host or guest: who decides about the world, and how the player of
//! this machine takes part.

use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::i18n::{t, tf};

use crate::angling::{News as Bite, State as LineState};
use crate::block;
use crate::physics::craft::{self, Refusal};
use crate::physics::layer::Halt;
use crate::physics::train::{Call, Seen, Use};
use crate::life::farm::Care;
use crate::land::hoard::Found;
use crate::life::village::{Speech, NAMES};
use crate::life::learn::Word;
use crate::life::{Order, Person, Species};
use crate::math::*;
use crate::net::client::{Client, News};
use crate::net::lan::Door;
use crate::net::gate::Failed;
use crate::net::visit::{Came, Visit};
use crate::net::protocol::{Look, ToServer};
use crate::net::rules::Rules;
use crate::net::server::{turned, Notice, Server, HOST};
use crate::physics::Cell;
use crate::sim::{Effect, Sim};
use crate::state::{AppMode, GameState};
use crate::survival::STEP;
use crate::{player, render};

/// Milliseconds a line of the talk stays on the picture.
const TALK: u32 = 9000;

pub enum Session {
    Alone,
    Host { door: Door, server: Server },
    Guest { visit: Visit, client: Client },
}

/// Somebody else in the same world, for the picture.
pub struct Shown {
    pub id: u32,
    pub name: String,
    pub pos: V3,
    pub yaw: f32,
    pub pitch: f32,
    pub stride: f32,
    pub gear: crate::survival::Outfit,
    /// The bed somebody lies in.
    pub bed: Option<Cell>,
}

impl Session {
    pub fn online(&self) -> bool {
        !matches!(self, Self::Alone)
    }

    pub fn guest(&mut self) -> Option<&mut Client> {
        match self {
            Self::Guest { client, .. } => Some(client),
            _ => None,
        }
    }

    pub fn others(&self) -> Vec<Shown> {
        match self {
            Self::Alone => Vec::new(),
            Self::Host { server, .. } => server
                .guests
                .iter()
                .filter_map(|g| {
                    let name = g.name.clone()?;
                    Some(Shown { id: g.id, name, pos: g.shown, yaw: g.yaw, pitch: g.pitch, stride: g.stride, gear: g.gear, bed: server.vigil.bed(g.id) })
                })
                .collect(),
            Self::Guest { client, .. } => client
                .seen()
                .map(|o| Shown { id: o.id, name: o.name.clone(), pos: o.pos, yaw: o.yaw, pitch: o.pitch, stride: o.stride, gear: o.gear, bed: o.bed })
                .collect(),
        }
    }
}

pub fn place(s: &GameState) -> V3 {
    let (x, y, z) = s.player.position();
    [x, y, z]
}

/// Number of the own player.
pub fn own(s: &GameState) -> u32 {
    match &s.session {
        Session::Guest { client, .. } => client.id,
        _ => HOST,
    }
}

fn house_file(s: &GameState) -> String {
    alloc::format!("worlds/{}/host.conf", s.current_world_id)
}

/// How this world was open the last time.
pub fn house(s: &GameState) -> Rules {
    crate::net::keys::read(&house_file(s)).and_then(|text| Rules::read(&text).ok()).unwrap_or_default()
}

/// Remember it for the next time. The password is only in it as a hash.
pub fn keep_house(s: &GameState, rules: &Rules) {
    if !s.current_world_id.is_empty() {
        crate::net::keys::keep(&house_file(s), &rules.write());
    }
}

/// Open the present world to others.
pub fn open(s: &mut GameState, rules: Rules) -> bool {
    if s.session.online() {
        return false;
    }
    let players = rules.limits.players;
    let names = alloc::format!("worlds/{}/names.txt", s.current_world_id);
    let Some(door) = Door::open(rules, &names, Some(&s.settings.name())) else { return false };
    let mut server = Server::new(s.vitals.survival, s.settings.day_seconds(), Some(s.settings.name()));
    server.absent = s.absent.clone();
    server.room = players;
    s.sim.world.journal.clear();
    s.sim.world.hosting = true;
    s.sim.bodies.bursts.clear();
    s.session = Session::Host { door, server };
    true
}

/// Leave the game of others, or close the own one.
pub fn close(s: &mut GameState) {
    if let Session::Host { server, .. } = &s.session {
        s.absent = crate::net::alone::everybody(server);
    }
    s.sim.world.hosting = false;
    s.sim.world.journal.clear();
    s.session = Session::Alone;
}

pub fn join(s: &mut GameState, address: &str, password: &str, trust: bool) -> bool {
    let name = s.settings.name();
    let Some(visit) = Visit::begin(address, &name, password, trust) else { return false };
    s.session = Session::Guest { visit, client: Client::new(&name) };
    true
}

/// Why the gate stayed closed.
fn stopped(why: Failed) -> String {
    String::from(t(match why {
        Failed::Stranger => "Another version of the game runs there, or no game at all.",
        Failed::Version { older: true } => "The server has an older version of the game. Its owner has to update it.",
        Failed::Version { older: false } => "The server has a newer version of the game. Update yours to join.",
        Failed::Broken => "The connection was disturbed. Try it again.",
        Failed::Changed => "This is not the server you know from this address. Somebody may pretend to be it. Join again only if you know why.",
        Failed::Password => "This game asks for a password.",
        Failed::Refused(why) => return String::from(t(&why)),
    }))
}

/// Take in what the server sent. Called for every picture.
pub fn read(s: &mut GameState) {
    s.sim.rough = s.settings.weather;
    let mut session = core::mem::replace(&mut s.session, Session::Alone);
    let mut lost = None;
    if let Session::Guest { visit, client } = &mut session {
        let name = s.settings.name();
        let bytes = match visit.read(&name) {
            Came::Bytes(bytes) => bytes,
            Came::Nothing => {
                client.out.clear();
                Vec::new()
            }
            Came::Broke => {
                say(s, "", t("The connection broke. Trying again..."));
                Vec::new()
            }
            Came::Again => {
                *client = Client::new(&name);
                Vec::new()
            }
            Came::Failed(why) => {
                s.menu.doubt = why == Failed::Changed && !visit.invited;
                lost = Some(stopped(why));
                Vec::new()
            }
            Came::Gone => {
                let why = if visit.played { "The connection to the game was lost." } else { "There is no game at this address." };
                lost = Some(String::from(t(why)));
                Vec::new()
            }
        };
        for news in client.receive(&bytes, &mut s.sim) {
            match news {
                News::Begin { survival, spawn, day_seconds, hour } => {
                    crate::slumber::reset(s);
                    render::set_day(day_seconds, hour);
                    s.day_seconds = day_seconds;
                    crate::state::enter_as_guest(s, survival, spawn);
                    if core::mem::replace(&mut visit.played, true) {
                        say(s, "", t("Connected again."));
                    }
                }
                News::Supplies(counts) => {
                    s.inventory.receive(&counts);
                    crate::game::sync_selected_block(&s.inventory, &mut s.player);
                }
                News::Strike { damage, from } => strike(s, damage, from),
                News::Teleport([x, y, z]) => s.player.move_to(x, y, z),
                News::Blast(pos) => shake(s, pos),
                News::Hour(hour) => render::set_day(s.day_seconds, hour),
                News::Night { lies, night } => crate::slumber::hear(s, lies, night),
                News::Said { from, text } => say(s, &from, &text),
                News::Speech(speech) => answer(s, speech),
                News::Story(board) => crate::campaign::hang(s, board),
                News::Cue(cue) => crate::campaign::perform(s, cue),
                News::Cannot(why) => refuse(s, why),
                News::Angled(what) => angled(s, what),
                News::Word(word) => told(s, word),
                News::Found(found) => {
                    let me = own(s);
                    found.chart.into_iter().for_each(|c| s.sim.learn_way(me, c));
                    show_find(s, &found);
                }
                News::Lost(why) => lost = lost.or(Some(String::from(t(&why)))),
            }
        }
        visit.write(&mut client.out);
    }
    s.session = session;
    if let Some(why) = lost {
        close(s);
        crate::menu::ended(s, &why);
    }
}

pub fn strike(s: &mut GameState, damage: f32, _from: V3) {
    if s.vitals.survival && damage > 0.0 {
        s.vitals.health -= damage;
        s.vitals.recovering = 5.0;
        s.struck = 1.0;
    }
}

/// The picture trembles after an explosion, less from afar.
fn shake(s: &mut GameState, from: V3) {
    let far = length(sub(from, place(s)));
    if let Some(sound) = &mut s.sound {
        sound.explosion(from);
    }
    s.shake = s.shake.max((1.0 - far / 40.0).clamp(0.0, 1.0));
}

fn refuse(s: &mut GameState, why: Refusal) {
    let text = match why {
        Refusal::TooLarge => "Too much hangs on this helm. A craft has at most 96 blocks.",
        Refusal::TooHeavy => "This is too heavy to float. Wood carries, stone pulls down.",
        Refusal::NoRails => "A vehicle needs a free track of three rails or more. Use it on a rail.",
        Refusal::NoWheels => "A helm needs water around the hull or at least two wheels.",
    };
    say(s, "", t(text));
}

/// Take the wheel. The bow is where the player looks.
fn board(s: &mut GameState, at: Cell) {
    if s.player.seat.is_some() {
        return;
    }
    let look = turned(s.player.yaw);
    match &mut s.session {
        Session::Guest { client, .. } => client.send(ToServer::Board(at)),
        _ => {
            if let Err(why) = s.sim.board(HOST, at, look) {
                refuse(s, why);
            }
        }
    }
}

/// The eye and its view for everything made of blocks. On or before a ship at
/// anchor that is where its blocks are, not where the waves show it.
pub fn sight(s: &GameState) -> ([f32; 3], f32, f32) {
    let (x, y, z) = s.player.eye_position();
    let eye = add([x, y, z], s.sway.shift);
    let ((sy, cy), (sp, cp)) = (sin_cos(s.player.yaw), sin_cos(s.player.pitch));
    let ray = [sy * cp, -sp, -cy * cp];
    let (at, way) = s.sim.bodies.moored.still(eye, ray, player::REACH);
    if way == ray {
        return (eye, s.player.yaw, s.player.pitch);
    }
    (at, atan2(way[0], -way[2]), -atan2(way[1], sqrt(way[0] * way[0] + way[2] * way[2])))
}

/// Everybody else, those on ships at anchor where the waves hold them.
pub fn others(s: &GameState) -> Vec<Shown> {
    let mut all = s.session.others();
    for o in &mut all {
        if let Some(ship) = s.sim.bodies.moored.below(o.pos) {
            o.pos = ship.point(o.pos);
        }
    }
    all
}

/// Step on the craft of somebody else. False if none is in view.
pub fn join_craft(s: &mut GameState) -> bool {
    if s.player.seat.is_some() {
        return false;
    }
    let (x, y, z) = s.player.eye_position();
    let (yaw, pitch) = (s.player.yaw, s.player.pitch);
    let (up, level) = sin_cos(-pitch);
    let ray = add(scale(turned(yaw), level), [0.0, up, 0.0]);
    let Some((body, on)) = s.sim.bodies.craft_in_view([x, y, z], ray, crate::player::REACH) else { return false };
    match &mut s.session {
        Session::Guest { client, .. } => client.send(ToServer::Join { body, on }),
        _ => {
            s.sim.bodies.join(HOST, body, on);
        }
    }
    true
}

/// Where the own seat is now, and the course of the craft. `Err` while its
/// blocks are still on the way.
fn seat(s: &GameState) -> Result<Option<(V3, f32)>, ()> {
    match &s.session {
        Session::Guest { client, .. } => client.ride.map(|(id, seat)| s.sim.seat(id, seat).ok_or(())).transpose(),
        _ => Ok(s.sim.riding(HOST).and_then(|(id, seat)| s.sim.seat(id, seat))),
    }
}

/// The view turns with the craft.
fn turn_along(s: &mut GameState, course: f32, before: f32) {
    let half = core::f32::consts::PI;
    let mut by = course - before;
    by -= if by > half { 2.0 * half } else if by < -half { -2.0 * half } else { 0.0 };
    s.player.yaw += by;
}

/// After a step of the world the rider is where the craft has got to, not a
/// step behind it.
pub fn follow(s: &mut GameState) {
    let Some((_, before)) = s.player.seat else { return };
    let Ok(Some((at, course))) = seat(s) else { return };
    turn_along(s, course, before);
    s.player.seat = Some((at, course));
}

/// Go along with a craft, steer it, or get off with the space bar.
pub fn ride(s: &mut GameState) {
    let Ok(place) = seat(s) else { return };
    let Some((at, course)) = place else {
        if let Some((at, _)) = s.player.seat.take() {
            let [x, y, z] = craft::footing(&s.sim.world, at);
            s.player.move_to(x, y, z);
        }
        return;
    };
    match s.player.seat {
        Some((_, before)) => {
            turn_along(s, course, before);
        }
        None => {
            s.player.jump = false;
            let engine = engine(s).is_some();
            say(s, "", t(crate::touch::say(if engine { "W S: drive, A D: switches, H: whistle, X: uncouple, V: look from outside, space: get off" } else { "W A S D: steer, V: look from outside, space: get off" })));
        }
    }
    s.player.seat = Some((at, course));
    let p = &mut s.player;
    let axis = |more: bool, less: bool| more as i8 - less as i8;
    let wish = [axis(p.forward, p.backward), axis(p.right, p.left)];
    let off = core::mem::take(&mut p.jump);
    match &mut s.session {
        Session::Guest { client, .. } if off => client.send(ToServer::Leave),
        Session::Guest { client, .. } => client.steer(wish),
        _ if off => s.sim.leave(HOST),
        _ => s.sim.steer(HOST, wish.map(|v| v as f32)),
    }
}

/// The engine the player is on.
pub fn engine(s: &GameState) -> Option<&Seen> {
    let ride = match &s.session {
        Session::Guest { client, .. } => client.ride,
        _ => s.sim.riding(HOST),
    };
    let (id, _) = ride?;
    s.sim.rails.seen.iter().find(|c| c.id == id && block::is_engine(c.kind))
}

pub fn call(s: &mut GameState, call: Call) {
    match &mut s.session {
        Session::Guest { client, .. } => client.send(ToServer::Call(call)),
        _ => s.sim.rails.call(HOST, call),
    }
}

/// The vehicle in view, if no block is before it. Somebody aboard means the
/// own engine when looking elsewhere.
fn vehicle_in_view(s: &GameState) -> Option<u32> {
    let (x, y, z) = s.player.eye_position();
    let (up, level) = sin_cos(-s.player.pitch);
    let ray = add(scale(turned(s.player.yaw), level), [0.0, up, 0.0]);
    let seen = s.sim.rails.in_view([x, y, z], ray, player::REACH);
    if s.player.seat.is_some() {
        return engine(s).map(|e| e.id).or(seen.map(|v| v.0));
    }
    let (id, far) = seen?;
    let wall = player::raycast(&s.sim.world, x, y, z, s.player.yaw, s.player.pitch);
    let wall = wall.filter(|w| block::is_solid(s.sim.world.get_block(w.x, w.y, w.z)));
    let behind = wall.is_none_or(|w| length(sub(crate::sim::middle([w.x, w.y, w.z]), [x, y, z])) + 0.5 > far);
    behind.then_some(id)
}

fn is_loco(s: &GameState, car: u32) -> bool {
    s.sim.rails.seen.iter().any(|c| c.id == car && c.kind == block::LOCO)
}

/// Step into a vehicle on rails, stoke it or load it. False if none is in view.
pub fn handle(s: &mut GameState) -> bool {
    let Some(car) = vehicle_in_view(s) else { return false };
    if is_loco(s, car) && crate::campaign::cold(s, car) {
        return true;
    }
    let with = s.inventory.selected_block().unwrap_or(block::AIR);
    match &mut s.session {
        Session::Guest { client, .. } => client.send(ToServer::Handle { car, with }),
        _ => match s.sim.rails.handle(HOST, car, with, s.inventory.count(with)) {
            Use::Taken(id, n) => {
                (0..n).for_each(|_| {
                    s.inventory.spend(id);
                });
                if let Some(sound) = &mut s.sound {
                    sound.near(crate::audio::sounds::material(id).touch, 0.8);
                }
            }
            Use::Given(id, n) => (0..n).for_each(|_| {
                s.inventory.add_block(id);
            }),
            Use::Boarded | Use::Nothing => {}
        },
    }
    true
}

/// Take a vehicle off the rails into the supplies. False if none is in view.
pub fn unrail(s: &mut GameState) -> bool {
    if s.player.seat.is_some() {
        return false;
    }
    let Some(car) = vehicle_in_view(s) else { return false };
    if is_loco(s, car) && crate::campaign::cold(s, car) {
        return true;
    }
    match &mut s.session {
        Session::Guest { client, .. } => client.send(ToServer::Unrail(car)),
        _ => {
            for (id, n) in s.sim.rails.take(car).unwrap_or_default() {
                (0..n).for_each(|_| {
                    s.inventory.add_block(id);
                });
            }
        }
    }
    true
}

/// Use what is in view: a switch or a charge. False for other blocks.
/// Look up or down on the platform of a lift, and off it goes.
pub fn lift(s: &mut GameState) -> bool {
    let pos = place(s);
    let Some(cab) = s.sim.lift_at(pos).filter(|_| s.player.pitch.abs() > 0.45) else { return false };
    let (powered, at) = (cab.powered, cab.cells[0]);
    if !powered {
        say(s, "", &t("The lift has no power."));
    } else if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Touch(at));
    } else if s.sim.ride_lift(pos, s.player.pitch) == Some(false) {
        say(s, "", &t("The lift goes no further. It stops where a floor begins beside its shaft."));
    }
    true
}

/// Somebody new to lifts is told how they work.
pub fn on_a_lift(s: &mut GameState) {
    if s.lift_hints < 2 {
        s.lift_hints += 1;
        say(s, "", &t("Lift: look up or down and press the right button."));
    }
}

/// Why a machine stands still, or that it runs.
fn inspect(s: &mut GameState, at: Cell, id: block::Id) -> bool {
    use crate::machines::wheel::State;
    let text = match block::item(id) {
        block::WATER_WHEEL => match crate::machines::wheel::state(&s.sim.world, at) {
            State::Turns(_) => "The wheel turns and gives power.",
            State::Dry => "The paddles do not reach the water. The wheel has to hang one block above it.",
            State::Deep => "The wheel is too deep in the water. It has to hang one block above it.",
            State::Blocked => "Something is in the way of the paddles.",
            State::Still => "The water stands still here. Rivers flow, and fastest in their middle.",
        },
        block::RAM => match crate::machines::pipes::ram(&s.sim.world, at) {
            crate::machines::pipes::State::Works => "The valve beats. One ram lifts the water 20 blocks, more on the same pipes lift it higher.",
            crate::machines::pipes::State::Dry => "The ram has to stand beside the water of a river.",
            crate::machines::pipes::State::Still => "The water stands still here. The ram lives on the push of a river.",
        },
        block::TAP => match s.sim.machines.pipes.taps.get(&at) {
            Some(crate::machines::pipes::Tap::Flows) => "Clear water, and nobody had to carry it.",
            Some(crate::machines::pipes::Tap::TooHigh(n)) => {
                let text = tf("The water does not climb this high, {} blocks are missing. Put another ram on the pipes.", &[n]);
                say(s, "", &text);
                return true;
            }
            _ => "No water. Pipes have to lead here from a ram beside a river.",
        },
        block::BELT if !s.sim.world.running.contains_key(&at) => "The belt needs power, or a water wheel beside it.",
        block::LIFT if s.sim.machines.lifts.cabs.iter().any(|c| c.cells.contains(&at) && !c.powered) => "The lift has no power.",
        block::LIFT => {
            if let Session::Guest { client, .. } = &mut s.session {
                client.send(ToServer::Touch(at));
            } else {
                s.sim.machines.lifts.call(at);
            }
            return true;
        }
        _ => return false,
    };
    say(s, "", &t(text));
    true
}

pub fn touch(s: &mut GameState, at: Cell) -> bool {
    let [x, y, z] = at;
    if s.sim.world.get_block(x, y, z) == block::HELM {
        board(s, at);
        return true;
    }
    let id = s.sim.world.get_block(x, y, z);
    if id == block::JOURNAL {
        crate::campaign::read(s, at);
        return true;
    }
    let hand = s.inventory.selected_block().unwrap_or(block::AIR);
    if tend(s, at, id, hand) {
        return true;
    }
    if block::item(id) == block::CHEST {
        if let Session::Guest { client, .. } = &mut s.session {
            client.send(ToServer::Touch(at));
        } else if let Some(found) = s.sim.open_chest(HOST, at) {
            found.goods.iter().for_each(|&(id, n)| s.inventory.gain(id, n));
            show_find(s, &found);
        }
        return true;
    }
    // With something in the hand one builds on.
    if block::is_machine(id) && (hand == block::AIR || !block::is_collectible(hand) || block::is_carried(hand) || matches!(block::item(id), block::WATER_WHEEL | block::TAP)) && inspect(s, at, id) {
        return true;
    }
    if let Some(text) = (hand == block::AIR || !block::is_collectible(hand) || block::is_carried(hand)).then(|| crate::ui::panel::note(&s.sim, at, id).or_else(|| crate::ui::ring::note(&s.sim, at, id))).flatten() {
        say(s, "", &text);
        return true;
    }
    if id == block::WORKBENCH {
        (s.backpack, s.lab, s.page) = (true, None, 1);
        crate::release_mouse(s);
        return true;
    }
    if matches!(id, block::LAB | block::DESK | block::PANEL | block::CONSOLE) {
        crate::release_mouse(s);
        (s.backpack, s.lab) = (true, Some(at));
        return true;
    }
    if block::item(id) == block::BED {
        crate::slumber::lie_down(s, at);
        return true;
    }
    if block::item(id) == block::GENERATOR || block::item(id) == block::BOILER && hand == block::COAL_ORE {
        return stoke(s, at);
    }
    if block::item(id) == block::FENCE {
        return moor(s, at);
    }
    let rail = block::item(id) == block::RAIL;
    if block::set(id).is_some_and(|s| s.open) {
        let me = place(s);
        let stands = |p: V3| crate::sim::whole(&s.sim.world, at).iter().any(|c| crate::survival::overlaps_player((p[0], p[1], p[2]), player::PLAYER_WIDTH, player::PLAYER_HEIGHT, (c[0], c[1], c[2])));
        if stands(me) || s.session.others().iter().any(|o| stands(o.pos)) {
            return true;
        }
    }
    if rail && !crate::physics::rail::is_switch(&s.sim.world, at) {
        return false;
    }
    if !rail && !matches!(block::item(id), block::DOOR | block::PADDOCK) && !matches!(id, block::SWITCH | block::SWITCH_ON | block::SWITCH_LIVE | block::CHARGE) {
        return false;
    }
    if let Some(sound) = &mut s.sound {
        let recipe = if matches!(block::item(id), block::DOOR | block::PADDOCK) { crate::audio::sounds::material(id).touch } else { crate::audio::sounds::SWITCH };
        sound.near(recipe, 0.6);
    }
    match &mut s.session {
        Session::Guest { client, .. } => client.send(ToServer::Touch(at)),
        _ => {
            s.sim.touch(at);
        }
    }
    true
}

/// Make fire, add wood or hang food over it. False if that does nothing.
fn tend(s: &mut GameState, at: Cell, id: block::Id, hand: block::Id) -> bool {
    let camp = block::logs(id).is_some();
    let burns = crate::fire::fuel(id).is_some() || id == block::CHARGE;
    let special = hand == block::ACID && crate::lab::uses::dissolves(id) || hand == block::FERTILIZER && matches!(id, block::GRASS | block::DIRT);
    let farms = hand == block::FERTILIZER && (block::is_plant(id) || block::is_field(id)) || hand == block::WHEAT && block::is_field(id) || hand == block::PICKAXE && matches!(id, block::GRASS | block::DIRT);
    let special = special || id == block::TORCH_OUT && matches!(hand, block::LIGHTER | block::TORCH) || matches!(hand, block::LIGHTER | block::TORCH) && id == block::BOILER || hand == block::FUEL_ROD && matches!(id, block::CORE | block::CORE_ON) || matches!(hand, block::DROPS | block::IRON) && block::item(id) == block::HEART;
    let sense = special || farms || if camp { matches!(hand, block::LIGHTER | block::TORCH | block::WOOD_LOG) || crate::hearth::roasted(hand).is_some() } else { hand == block::LIGHTER && burns };
    if !sense {
        return false;
    }
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Touch(at));
    } else {
        match s.sim.tend(at, hand) {
            Some(true) => {
                s.inventory.spend(hand);
            }
            Some(false) => {}
            // Wet or full: nothing is built there either.
            None => return true,
        }
    }
    if let Some(sound) = &mut s.sound {
        sound.near(if farms { crate::audio::sounds::material(if hand == block::PICKAXE { block::DIRT } else { block::LEAVES }).touch } else if hand == block::ACID { crate::audio::sounds::FIZZ } else if hand == block::LIGHTER { crate::audio::sounds::CLICK } else { crate::audio::sounds::material(block::WOOD_LOG).touch }, 0.8);
    }
    true
}

/// A click on the page of the laboratory, desk or panel that is open.
pub fn operate(s: &mut GameState, x: i32, y: i32) {
    let Some(at) = s.lab else { return };
    let (w, h) = (s.canvas_w, s.canvas_h);
    let clicked = match s.sim.world.get_block(at[0], at[1], at[2]) {
        block::DESK => match crate::ui::desk::click(w, h, x, y) {
            Some(crate::ui::desk::Click::Look(topic)) => {
                s.topic = topic;
                true
            }
            Some(crate::ui::desk::Click::Finish) => return find_out(s, at),
            None => false,
        },
        block::PANEL => match (crate::ui::panel::click(w, h, x, y), s.sim.reactors.of(at)) {
            (Some(wish), Some(core)) => {
                if let Session::Guest { client, .. } = &mut s.session {
                    client.send(ToServer::Rods(at, (wish * 100.0 + 0.5) as u8));
                } else {
                    s.sim.reactors.rods(core, wish);
                }
                true
            }
            _ => false,
        },
        block::CONSOLE => {
            let asked = s.sim.rings.of(at).and_then(|c| Some((c, crate::ui::ring::click(w, h, x, y, s.sim.rings.units.get(&c)?.wish)?)));
            if let Some((heart, wish)) = asked {
                if let Session::Guest { client, .. } = &mut s.session {
                    client.send(ToServer::Ring(at, [wish.field, wish.gas, wish.heating].map(|v| (v * 100.0 + 0.5) as u8)));
                } else {
                    s.sim.rings.ask(heart, wish);
                }
            }
            asked.is_some()
        }
        _ => {
            if let Some(deed) = crate::ui::bench::click(w, h, x, y) {
                work(s, deed);
            }
            false
        }
    };
    if let Some(sound) = s.sound.as_mut().filter(|_| clicked) {
        sound.near(crate::audio::sounds::CLICK, 0.7);
    }
}

/// Finish the topic that is open on the desk.
fn find_out(s: &mut GameState, at: Cell) {
    let study = &crate::research::STUDIES[s.topic as usize % crate::research::STUDIES.len()];
    let done = if let Session::Guest { client, .. } = &mut s.session {
        let (research, inventory) = (&s.sim.science.research, &s.inventory);
        let ready = !research.knows(study.topic) && research.missing(study, &|id| inventory.count(id)).next().is_none();
        if ready {
            client.send(ToServer::Study(at, s.topic));
        }
        ready
    } else {
        crate::research::study(&mut s.sim.science.research, s.topic, &mut s.inventory)
    };
    if done {
        crate::game::sync_selected_block(&s.inventory, &mut s.player);
        say(s, "", &tf("Found out: {}", &[&t(study.name)]));
    }
    if let Some(sound) = &mut s.sound {
        sound.near(if done { crate::audio::sounds::PICK_UP } else { crate::audio::sounds::CLICK }, 1.0);
    }
}

/// Tell what a reactor nearby is up to, once for every worse state.
pub fn heed_alarm(s: &mut GameState) {
    use crate::reactor::Alarm;
    let pos = place(s);
    let near = s.sim.reactors.units.iter().filter(|(c, _)| length(sub(crate::sim::middle(**c), pos)) < 80.0);
    let worst = near.map(|(_, u)| u.core.alarm()).max_by_key(|a| *a as u8).unwrap_or(Alarm::Quiet);
    if worst as u8 > s.alarm {
        let text = match worst {
            Alarm::Quiet => "",
            Alarm::Hot => "The reactor gets too hot. More water, or push the rods in!",
            Alarm::Breaking => "The fuel breaks. Get away or cool it at once!",
            Alarm::Molten => "The core has molten. Keep away from it and shut it in with concrete.",
        };
        say(s, "", t(text));
    }
    s.alarm = worst as u8;
}

/// Tell what has happened to a Tokamak nearby.
pub fn heed_ring(s: &mut GameState) {
    use crate::tokamak::Event;
    let pos = place(s);
    let near = s.sim.rings.units.iter().filter(|(c, _)| length(sub(crate::sim::middle(**c), pos)) < 80.0);
    let Some((count, event)) = near.map(|(_, u)| u.news).max_by_key(|n| n.0) else {
        s.ring_news = None;
        return;
    };
    // What happened before somebody came is no news.
    if s.ring_news.is_some_and(|n| n != count) {
        let text = match event {
            Some(Event::Lights) => "The gas burns by itself. Switch the heating off!",
            Some(Event::Quench) => "The coils got too warm and lost their field.",
            Some(Event::BreaksOff) => "The gas has touched the wall and is out. Less gas or more field!",
            Some(Event::Cracks) => "The worn ring has lost a part.",
            None => "",
        };
        if !text.is_empty() {
            say(s, "", t(text));
        }
    }
    s.ring_news = Some(count);
}

/// Do something with the flask of the open laboratory.
pub fn work(s: &mut GameState, deed: crate::lab::Deed) {
    use crate::lab::Deed;
    let Some(at) = s.lab else { return };
    if matches!(deed, Deed::Add(id) if s.inventory.count(id) == 0) {
        return;
    }
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Work(at, deed));
    } else if let Some(given) = s.sim.labs.work(&s.sim.world, at, deed) {
        if let Deed::Add(id) = deed {
            s.inventory.spend(id);
        }
        s.sim.science.took(&given);
        for (id, count) in given {
            (0..count).for_each(|_| {
                s.inventory.add_block(id);
            });
        }
    } else {
        return;
    }
    if let Some(sound) = &mut s.sound {
        use crate::audio::sounds;
        sound.near(match deed {
            Deed::Burner(_) => sounds::CLICK,
            Deed::Water | Deed::Pour | Deed::Add(block::ACID | block::LYE) => sounds::PLOP,
            _ => sounds::material(block::GLASS).touch,
        }, 0.7);
    }
}

/// Coal from the supplies into a generator.
fn stoke(s: &mut GameState, at: Cell) -> bool {
    let [x, y, z] = at;
    let full = match block::fuel(s.sim.world.get_block(x, y, z)) {
        Some(now) => now == block::TANK,
        None => s.sim.boilers.units.get(&at).is_some_and(|u| u.fire.coal > crate::sim::firebox::BUNKER - 1.0),
    };
    let coal = s.inventory.count(block::COAL_ORE);
    if full || coal == 0 {
        say(s, "", t(if coal == 0 { "A generator burns coal. You have none." } else { "It is full of coal." }));
        return true;
    }
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Touch(at));
    } else {
        for _ in 0..s.sim.stoke(at, coal) {
            s.inventory.spend(block::COAL_ORE);
        }
    }
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::material(block::COAL_ORE).touch, 0.8);
    }
    true
}

/// Lie down: the place to come back to, and the night passes.
/// While the eyes are shut the night passes.


/// Where the player comes back to life: the own bed, else the first place.
pub fn home(s: &mut GameState) -> (f32, f32, f32) {
    if let Some([x, y, z]) = s.home {
        s.sim.world.ensure_chunks_around(x, z, 2);
        if block::item(s.sim.world.get_block(x, y, z)) == block::BED {
            return (x as f32 + 0.5, y as f32 + 0.1, z as f32 + 0.5);
        }
        s.home = None;
    }
    s.sim.world.load_start();
    s.sim.world.spawn()
}

pub fn say(s: &mut GameState, from: &str, text: &str) {
    let line = if from.is_empty() { String::from(text) } else { alloc::format!("{}: {}", from, text) };
    s.talk.push((line, anyos_std::sys::uptime_ms()));
    if s.talk.len() > 6 {
        s.talk.remove(0);
    }
}

pub fn forget_old_talk(s: &mut GameState, now: u32) {
    s.talk.retain(|(_, then)| now.wrapping_sub(*then) < TALK);
}

/// Send a line everybody reads.
pub fn talk(s: &mut GameState, text: &str) {
    let text = String::from(text.trim());
    if text.is_empty() {
        return;
    }
    match &mut s.session {
        Session::Guest { client, .. } => client.send(ToServer::Chat(text)),
        Session::Host { server, .. } => {
            let name = s.settings.name();
            server.say(&name, &text);
            say(s, &name, &text);
        }
        Session::Alone => {}
    }
}

/// One step of everything outside the own player.
pub fn step(s: &mut GameState) {
    let now = anyos_std::sys::uptime_ms();
    let hour = render::hour(now);
    let pos = place(s);
    let (yaw, pitch) = (s.player.yaw, s.player.pitch);
    s.shake = (s.shake - STEP * 1.6).max(0.0);
    s.struck = (s.struck - STEP * 2.0).max(0.0);
    rattle(s);
    let mut session = core::mem::replace(&mut s.session, Session::Alone);
    let mut effects = Vec::new();
    let mut people = alloc::vec![Person { id: HOST, pos, ahead: turned(yaw), hand: s.inventory.selected_block().unwrap_or(block::AIR), mortal: s.vitals.survival && !crate::campaign::reads(s) }];
    s.sim.shielded.clear();
    s.sim.shielded.extend(s.vitals.suit.then_some(HOST));
    match &mut session {
        Session::Guest { visit, client } => {
            client.hold(s.inventory.selected_block().unwrap_or(block::AIR));
            client.step(&mut s.sim, pos, yaw, pitch, STEP);
            visit.write(&mut client.out);
            s.session = session;
            return;
        }
        Session::Host { door, server } => {
            effects = door.step(server, &mut s.sim, hour);
            people.extend(server.people());
            s.sim.shielded.extend(server.shielded());
        }
        Session::Alone => {}
    }
    effects.extend(s.sim.step(&people, render::dark(hour), STEP));
    if s.sim.gale.warns(pos) {
        say(s, "", t("The storm shakes what has no hold. Prop it up or keep away!"));
    }
    let inventory = &mut s.inventory;
    s.sim.bodies.collect(pos, STEP, |id| inventory.add_block(id));
    for effect in &effects {
        match *effect {
            Effect::Strike { person: HOST, damage, from } => strike(s, damage, from),
            Effect::Give { person: HOST, id, count } => {
                for _ in 0..count {
                    s.inventory.add_block(id);
                }
            }
            Effect::Ask { helper, person: HOST, id, count } => {
                let count = s.inventory.hand_out(id, count);
                s.sim.life.supply(helper, id, count);
            }
            Effect::Word { person: HOST, word } => told(s, word),
            Effect::Angled { person: HOST, news } => angled(s, news),
            Effect::Blast(at) => shake(s, at),
            // Falling masonry hurts.
            Effect::Impact(hit) if hit.speed > 5.0 && length(sub(hit.pos, add(pos, [0.0, 0.9, 0.0]))) < 1.4 => {
                strike(s, hit.speed * 1.5, hit.pos);
            }
            _ => {}
        }
    }
    if let Session::Host { server, .. } = &mut session {
        let me = Look { id: HOST, pos, yaw, pitch, gear: s.vitals.outfit(), bed: server.vigil.bed(HOST) };
        server.step(&mut s.sim, &effects, Some(me), hour, STEP);
        if core::mem::take(&mut server.morning) {
            render::set_day(server.day_seconds, crate::rest::MORNING);
        }
        crate::campaign::serve(s, server);
        let (lies, night) = server.night(HOST);
        crate::slumber::hear(s, lies, night);
        for (name, notice) in core::mem::take(&mut server.news) {
            match notice {
                Notice::Joined => say(s, "", &tf("{} joined", &[&name])),
                Notice::Left => say(s, "", &tf("{} has left", &[&name])),
                Notice::Said(text) => say(s, &name, &text),
            }
        }
    }
    s.session = session;
}

pub fn dig(s: &mut GameState, at: Cell) {
    let by = place(s);
    match &mut s.session {
        Session::Guest { client, .. } => {
            // Shown at once, the server tells the rest.
            client.send(ToServer::Break(at));
            if s.sim.world.ice_time(at, false).is_some() {
                return;
            }
            for [x, y, z] in crate::sim::whole(&s.sim.world, at) {
                s.sim.world.set_block(x, y, z, block::AIR);
            }
        }
        _ => s.sim.dig_as(HOST, at, by),
    }
}

/// Put the block in hand into a free cell.
pub fn put(s: &mut GameState, at: Cell) {
    let Some(id) = s.inventory.selected_block() else { return };
    let [x, y, z] = at;
    if block::is_vehicle(id) {
        let by = place(s);
        match &mut s.session {
            // The answer comes with the supplies.
            Session::Guest { client, .. } => client.send(ToServer::Place(at, id)),
            _ if s.sim.put(at, id, by) => {
                s.inventory.consume_selected();
            }
            _ => refuse(s, Refusal::NoRails),
        }
        return;
    }
    let by = place(s);
    let Some(cells) = crate::sim::pieces(&s.sim.world, id, at, by) else { return };
    let fills = cells.iter().any(|(_, id)| block::is_solid(*id));
    let within = |p: V3| {
        cells.iter().any(|(c, _)| crate::survival::overlaps_player((p[0], p[1], p[2]), player::PLAYER_WIDTH, player::PLAYER_HEIGHT, (c[0], c[1], c[2])))
    };
    if fills && within(by) || s.session.others().iter().any(|o| within(o.pos)) {
        return;
    }
    match &mut s.session {
        Session::Guest { client, .. } => {
            client.send(ToServer::Place(at, id));
            cells.into_iter().for_each(|([x, y, z], id)| s.sim.world.set_block(x, y, z, id));
        }
        _ => {
            if !s.sim.put_as(HOST, at, id, by, turned(s.player.yaw)) {
                return;
            }
        }
    }
    crate::game::learn(s, crate::lessons::Deed::Put);
    s.inventory.consume_selected();
    if id == block::CORE {
        say(s, "", t("Water does not climb. Dig the pool beside a lake or river, no higher than its surface, and let it in by a ditch."));
    }
    if let Some(sound) = &mut s.sound {
        sound.at(crate::audio::sounds::material(id).touch, crate::sim::middle(at), 1.0, 8.0);
    }
}

/// The creature in view, if it is nearer than the blocks behind it.
fn in_view(s: &GameState) -> Option<u32> {
    let (x, y, z) = s.player.eye_position();
    let eye = [x, y, z];
    let (sy, cy) = sin_cos(s.player.yaw);
    let (sp, cp) = sin_cos(s.player.pitch);
    let Some((id, far)) = s.sim.life.looked_at(eye, [sy * cp, -sp, -cy * cp], 3.6) else { return None };
    if let Some(wall) = player::raycast(&s.sim.world, x, y, z, s.player.yaw, s.player.pitch) {
        if length(sub(crate::sim::middle([wall.x, wall.y, wall.z]), eye)) < far {
            return None;
        }
    }
    Some(id)
}

/// Speak to somebody of a village. False if nobody is in view.
pub fn speak(s: &mut GameState) -> bool {
    let Some(id) = in_view(s) else { return false };
    if !s.sim.life.creatures.iter().any(|c| c.id == id && c.species == Species::Villager) {
        return false;
    }
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Talk(id));
        return true;
    }
    if crate::campaign::speak(s, id) {
        s.deal = None;
        return true;
    }
    crate::campaign::close(s);
    let inventory = &mut s.inventory;
    if let Some(speech) = s.sim.life.talk(id, HOST, |id| inventory.count(id)) {
        if speech.thanks {
            inventory.trade(speech.favour.want, speech.favour.give);
        }
        answer(s, speech);
        let at = cell(place(s));
        if let Some(chart) = s.sim.told_way(HOST, &speech, at) {
            show_find(s, &Found { goods: Vec::new(), chart: Some(chart) });
        }
    }
    true
}

/// Look after the animal in view with what is in the hand. False if there
/// is none.
pub fn care(s: &mut GameState) -> bool {
    let Some(id) = in_view(s) else { return false };
    let hand = s.inventory.selected_block().unwrap_or(block::AIR);
    let Some(c) = s.sim.life.creatures.iter().find(|c| c.id == id) else { return false };
    let (species, pos, farm) = (c.species, c.pos, c.farm);
    // Guests do not know whether it is hungry, the host tells.
    let Some(care) = c.care(hand) else { return false };
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Care { animal: id, with: hand });
    } else if let Some((_, spent, given)) = s.sim.life.care(id, HOST, hand) {
        if let Some(id) = spent {
            s.inventory.spend(id);
        }
        if let Some((id, n)) = given {
            (0..n).for_each(|_| {
                s.inventory.add_block(id);
            });
        }
    }
    use crate::audio::sounds;
    let (recipe, line) = match care {
        Care::Feed => (sounds::MUNCH, Some(match (&farm.genes.female, farm.carries > 0.0) {
            (_, true) => "She will have young soon.",
            (true, _) => "A female. With a fed male beside her she will have young.",
            (false, _) => "A male. With a fed female beside him there will be young.",
        })),
        Care::Rope | Care::Untie => (sounds::ROPE, None),
        Care::Take(block::WOOL, _) => (sounds::SHEARS, None),
        Care::Take(..) => (sounds::MILKING, None),
        Care::NotHungry => (sounds::voice(species), Some("It has eaten enough for now.")),
        Care::TooYoung => (sounds::voice(species), Some("It is still young. Give it time to grow.")),
        Care::NotReady if !farm.genes.female && matches!(species, Species::Hen | Species::Shaggy) => (sounds::voice(species), Some("A male. It gives neither milk nor eggs.")),
        Care::NotReady if species == Species::Hen => (sounds::voice(species), Some("Hens that are fed lay eggs by themselves.")),
        Care::NotReady if species == Species::Hopper => (sounds::voice(species), None),
        Care::NotReady => (sounds::voice(species), Some("It has nothing to give yet. Feed it hay and wait.")),
    };
    if let Some(sound) = &mut s.sound {
        sound.at(recipe, pos, 0.9, 7.0);
    }
    if let Some(line) = line.map(t).filter(|line| !s.talk.iter().any(|(old, _)| old == line)) {
        say(s, "", line);
    }
    true
}

/// Tie the animals on the own rope to a fence. False without one.
fn moor(s: &mut GameState, at: Cell) -> bool {
    let me = own(s);
    if !s.sim.life.leads(me) {
        return false;
    }
    let tied = match &mut s.session {
        Session::Guest { client, .. } => {
            client.send(ToServer::Moor(at));
            true
        }
        _ => s.sim.life.moor(HOST, at),
    };
    if let Some(sound) = s.sound.as_mut().filter(|_| tied) {
        sound.near(crate::audio::sounds::ROPE, 0.8);
    }
    true
}

/// Put on what is in the hand, or take it off. False if it cannot be worn.
pub fn wear(s: &mut GameState) -> bool {
    use crate::survival::Outfit;
    let Some(outfit) = s.inventory.selected_block().and_then(Outfit::of) else { return false };
    let on = s.vitals.outfit() != outfit;
    let now = if on { outfit } else { Outfit::None };
    s.vitals.wear(now);
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Gear(now));
    }
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::CLICK, 0.8);
    }
    say(s, "", t(match (outfit, on) {
        (Outfit::Suit, true) => "Protective suit on. Radiation hardly gets through.",
        (Outfit::Suit, false) => "Protective suit off.",
        (_, true) => "Diving gear on. The bottle lasts four minutes.",
        _ => "Diving gear off.",
    }));
    true
}

/// Throw one of what is in the hand away.
pub fn toss(s: &mut GameState) {
    let Some(id) = s.inventory.selected_block().filter(|id| block::is_collectible(*id)) else { return };
    let (eye, yaw, pitch) = sight(s);
    let ((sy, cy), (sp, cp)) = (sin_cos(yaw), sin_cos(pitch));
    let look = [sy * cp, -sp, -cy * cp];
    if !s.inventory.spend(id) {
        return;
    }
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Toss(id, look));
    } else {
        s.sim.bodies.toss(id, eye, look);
    }
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::CAST, 0.4);
    }
}

/// Eat or drink what is in the hand. False if it is no food.
pub fn eat(s: &mut GameState) -> bool {
    let Some(id) = s.inventory.selected_block() else { return false };
    let Some(good) = crate::survival::food(id) else { return false };
    if !s.vitals.survival || s.vitals.health >= 100.0 {
        return true;
    }
    s.vitals.health = (s.vitals.health + good).min(100.0);
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Eat(id));
    }
    s.inventory.spend(id);
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::MUNCH, 0.9);
    }
    true
}

/// Fill the bucket in the hand, or throw its water. False without one.
pub fn pour(s: &mut GameState) -> bool {
    use crate::fire::bucket;
    let Some(hand) = s.inventory.selected_block() else { return false };
    let Some(other) = bucket::left(hand).filter(|_| s.inventory.count(hand) > 0) else { return false };
    let (eye, yaw, pitch) = sight(s);
    let ((sy, cy), (sp, cp)) = (sin_cos(yaw), sin_cos(pitch));
    let look = [sy * cp, -sp, -cy * cp];
    let world = &s.sim.world;
    let Some(at) = (if hand == block::BUCKET { bucket::scoops(world, eye, look) } else { Some(bucket::lands(world, eye, look)) }) else { return true };
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Touch(at));
    } else if s.sim.tend(at, hand) != Some(true) {
        return true;
    }
    if s.inventory.trade((hand, 1), (other, 1)) {
        s.inventory.bind(other);
    }
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::SPLASH, 0.8);
    }
    true
}

/// Throw out the line of the rod in the hand. False without one.
pub fn cast(s: &mut GameState) -> bool {
    let (me, pos) = (own(s), place(s));
    if s.inventory.selected_block() != Some(block::ROD) || s.player.seat.is_some() || crate::angling::dives(&s.sim.world, pos) {
        return false;
    }
    let (sy, cy) = sin_cos(s.player.yaw);
    let (sp, cp) = sin_cos(s.player.pitch);
    let look = [sy * cp, -sp, -cy * cp];
    match &mut s.session {
        Session::Guest { client, .. } if s.sim.angling.line(me).is_none() => client.send(ToServer::Cast(look)),
        Session::Guest { .. } => {}
        _ => {
            s.sim.angling.cast(&s.sim.world, me, pos, look);
        }
    }
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::CAST, 0.8);
    }
    true
}

/// Begin to draw the bow in the hand. False without one.
pub fn draw(s: &mut GameState) -> bool {
    if s.inventory.selected_block() != Some(block::BOW) || s.player.seat.is_some() {
        return false;
    }
    if s.inventory.count(block::ARROW) == 0 {
        say(s, "", t("You have no arrows."));
        return true;
    }
    let me = own(s);
    s.sim.archery.draw(me);
    if let Session::Guest { client, .. } = &mut s.session {
        client.send(ToServer::Draw);
    }
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::DRAW, 0.8);
    }
    true
}

/// Let the arrow go. Another thing in the hand only relaxes the string.
pub fn loose(s: &mut GameState) {
    let me = own(s);
    let pull = s.sim.archery.pull(me);
    if pull <= 0.0 {
        return;
    }
    let ready = s.inventory.selected_block() == Some(block::BOW) && s.app_mode == crate::state::AppMode::InGame;
    let (x, y, z) = s.player.eye_position();
    let (sy, cy) = sin_cos(s.player.yaw);
    let (sp, cp) = sin_cos(s.player.pitch);
    let look = [sy * cp, -sp, -cy * cp];
    let flies = match &mut s.session {
        Session::Guest { client, .. } => {
            client.send(ToServer::Loose(ready.then_some(look)));
            s.sim.archery.relax(me);
            false
        }
        _ if !ready => {
            s.sim.archery.relax(me);
            false
        }
        _ => s.sim.archery.loose(me, [x, y, z], look),
    };
    if flies {
        s.inventory.spend(block::ARROW);
    }
    if ready && pull > 0.2 {
        if let Some(sound) = &mut s.sound {
            sound.near(crate::audio::sounds::LOOSE, 0.5 + pull * 0.4);
        }
    }
}

/// Turn the reel or let it go. False without a line outside.
pub fn reel(s: &mut GameState, on: bool) -> bool {
    let me = own(s);
    let Some(line) = s.sim.angling.lines.iter_mut().find(|l| l.person == me) else { return false };
    let news = match &mut s.session {
        Session::Guest { client, .. } => {
            if line.reels != on {
                line.reels = on;
                client.send(ToServer::Reel(on));
            }
            None
        }
        _ => s.sim.angling.reel(me, on),
    };
    if let Some(news) = news {
        angled(s, news);
    }
    true
}

/// Tell the player what the line does.
/// The own helper has something to say.
fn told(s: &mut GameState, word: Word) {
    let line = match word {
        Word::Wronged(name) => return say(s, NAMES[name as usize], t("Hey! Leave our house alone!")),
        Word::Halt(why) => {
            let line = match why {
                Halt::Empty => "The track wagon has no rails left. Load it by right-click.",
                Halt::NoGround => "There is no ground for the next rail. Build a bridge.",
                Halt::Blocked => "Something is in the way of the next rail.",
            };
            return say(s, "", t(line));
        }
        Word::Watched => String::from(t("I have watched you. I can build that as well.")),
        Word::Nothing => String::from(t("Show me first: build something while I watch.")),
        Word::Lacks(id, count) => tf("I still need {} × {}", &[&alloc::format!("{}", count), &t(block::name(id))]),
        Word::Done => String::from(t("It is finished!")),
        Word::Better(skill, level) => tf("I am getting better: {}, level {}", &[&t(skill.name()), &alloc::format!("{}", level)]),
    };
    say(s, t("Helper"), &line);
}

fn angled(s: &mut GameState, news: Bite) {
    use crate::audio::sounds;
    crate::campaign::angled(s, &news);
    let (recipe, line) = match news {
        Bite::Splash => (sounds::PLOP, None),
        Bite::Bites => (sounds::BITE, Some(String::from(t("Something bites! Right-click to strike.")))),
        Bite::Hooked => (sounds::SPLASH, Some(String::from(t("Hold the right mouse button to reel in. Let go when the line gets tight.")))),
        Bite::Snapped => (sounds::SNAP, Some(String::from(t("The line has snapped.")))),
        Bite::Escaped => (sounds::PLOP, Some(String::from(t("The fish got away.")))),
        Bite::Caught(kind, weight) => {
            let grams = (weight * 10.0 + 0.5) as u32;
            (sounds::SPLASH, Some(tf("Caught: {}, {} kg", &[&t(kind.name()), &alloc::format!("{}.{}", grams / 10, grams % 10)])))
        }
    };
    if let Some(sound) = &mut s.sound {
        sound.near(recipe, 0.9);
    }
    if let Some(line) = line.filter(|line| !s.talk.iter().any(|(old, _)| old == line)) {
        say(s, "", &line);
    }
}

/// The ratchet of the own reel, faster while a fish runs.
fn rattle(s: &mut GameState) {
    let me = own(s);
    let Some(line) = s.sim.angling.line(me) else { return };
    let wait = match line.state {
        LineState::Fight if line.reels => 0.13,
        LineState::Fight => 0.07,
        LineState::Waiting if line.reels => 0.13,
        _ => return,
    };
    s.rattle -= STEP;
    if s.rattle <= 0.0 {
        s.rattle = wait;
        if let Some(sound) = &mut s.sound {
            sound.near(crate::audio::sounds::RATCHET, 0.5);
        }
    }
}

/// What somebody of a village says, in the language of this player.
fn answer(s: &mut GameState, speech: Speech) {
    s.goals.favours = s.goals.favours.saturating_add(speech.thanks as u16);
    if let Some(sound) = &mut s.sound {
        sound.near(if speech.thanks { crate::audio::sounds::PICK_UP } else { crate::audio::sounds::VILLAGER }, 0.9);
    }
    s.deal = Some((speech, anyos_std::sys::uptime_ms()));
}

/// Say what was in a chest and what a chart shows.
fn show_find(s: &mut GameState, found: &Found) {
    if !found.goods.is_empty() {
        let all: Vec<String> = found.goods.iter().map(|&(id, n)| alloc::format!("{} × {}", n, t(block::name(id)))).collect();
        say(s, t("In the chest"), &all.join(", "));
    }
    if let Some(chart) = found.chart {
        say(s, "", &tf("A map shows you a place: {}. Look at it with M.", &[&t(crate::land::hoard::name(chart.kind))]));
    }
    if let Some(sound) = &mut s.sound {
        sound.near(crate::audio::sounds::PICK_UP, 1.0);
    }
}

/// Whether the player can use a workbench.
pub fn bench(s: &GameState) -> bool {
    crate::inventory::bench_near(&s.sim.world, place(s))
}

/// Twice a second: has a task been done?
pub fn look_at_goals(s: &mut GameState) {
    s.goals_in = s.goals_in.saturating_sub(1);
    if s.goals_in > 0 {
        return;
    }
    s.goals_in = 30;
    crate::campaign::tick(s);
    let (me, at) = (own(s), cell(place(s)));
    if let Some(chart) = s.sim.arrive(me, at) {
        s.goals.places = s.goals.places.saturating_add(1);
        say(s, "", &tf("You have found it: {}", &[&t(crate::land::hoard::name(chart.kind))]));
        crate::campaign::arrived(s, chart.kind);
    }
    if !s.vitals.survival {
        return;
    }
    let pos = place(s);
    let [x, y, z] = cell(pos);
    let world = &s.sim.world;
    let site = world.site(x, z).filter(|p| p.reach(x, z) > 0.9);
    let lamp = (-5..=5).any(|dx| (-5..=5).any(|dz| (-3..=4).any(|dy| world.get_block(x + dx, y + dy, z + dz) == block::LAMP_ON)));
    let inventory = &s.inventory;
    let facts = crate::goals::Facts {
        count: &|id| inventory.count(id),
        bench: bench(s),
        place: site.map(|p| p.kind),
        height: pos[1],
        favours: s.goals.favours,
        places: s.goals.places,
        lamp,
        wheel: world.running.keys().any(|c| world.get_block(c[0], c[1], c[2]) == block::WATER_WHEEL && length(sub(crate::sim::middle(*c), pos)) < 8.0),
        rides: s.player.seat.is_some(),
        known: s.sim.science.research.known,
        town: world.village(x, z).is_some_and(|v| world.lit(v.pos)),
        reactor: s.sim.reactors.units.values().any(|u| u.out.power > 200.0),
        ring: s.sim.rings.units.values().map(|u| u.out.power).fold(0.0, f32::max),
        towns: world.towns.keys().filter(|site| world.lit(**site)).count(),
        steam: engine(s).is_some_and(|e| e.speed.abs() > 3.0),
    };
    let mut goals = s.goals;
    let done: Vec<&str> = goals.check(&facts).collect();
    s.goals = goals;
    if !s.settings.tasks {
        return;
    }
    for name in done {
        say(s, "", &tf("Task done: {}", &[&t(name)]));
        if let Some(sound) = &mut s.sound {
            sound.near(crate::audio::sounds::PICK_UP, 1.0);
        }
    }
}

/// Hit the creature in view.
pub fn hit(s: &mut GameState) -> bool {
    let Some(id) = in_view(s) else { return false };
    let friend = s.sim.life.creatures.iter().any(|c| c.id == id && matches!(c.species, Species::Helper | Species::Villager));
    let now = anyos_std::sys::uptime_ms();
    if friend || now.wrapping_sub(s.hit_at) < 300 {
        return true;
    }
    s.hit_at = now;
    let by = place(s);
    match &mut s.session {
        Session::Guest { client, .. } => client.send(ToServer::Hit(id)),
        _ => {
            s.sim.hit(id, 9.0, by);
        }
    }
    true
}

/// Order of the own helper, None without one.
pub fn helper(s: &GameState) -> Option<Order> {
    let own = own(s);
    s.sim.life.creatures.iter().find(|c| c.species == Species::Helper && c.master == own).map(|c| c.order)
}

pub fn call_helper(s: &mut GameState) {
    let pos = place(s);
    match &mut s.session {
        Session::Guest { client, .. } => client.send(ToServer::CallHelper),
        _ => s.sim.life.call_helper(HOST, pos),
    }
}

pub fn order(s: &mut GameState, order: Order) {
    let own = own(s);
    let Some(c) = s.sim.life.creatures.iter_mut().find(|c| c.species == Species::Helper && c.master == own) else { return };
    c.order(order);
    let helper = c.id;
    if let Some(client) = s.session.guest() {
        client.send(ToServer::Order { helper, order });
    }
}

/// Leave a world whatever it is.
pub fn leave(s: &mut GameState) {
    crate::save_if_needed(s);
    close(s);
    s.in_world = false;
    s.chat = None;
    s.orders = false;
    s.app_mode = AppMode::MainMenu;
}
