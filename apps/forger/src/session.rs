//! Alone, host or guest: who decides about the world, and how the player of
//! this machine takes part.

pub mod console;
mod entry;
mod finds;
mod gear;
mod hands;
mod ride;
pub use ride::rests;
mod talk;

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};
use crate::{block, player};
use crate::life::Person;
use crate::math::*;
use crate::net::client::Client;
use crate::net::lan::Door;
use crate::net::protocol::Look;
use crate::net::server::{HOST, Notice, Server, turned};
use crate::net::visit::Visit;
use crate::physics::Cell;
use crate::sim::Effect;
use crate::state::GameState;
use crate::survival::{Cause, STEP};

pub use entry::{close, house, join, keep_house, leave, open, read};
pub use finds::look_at_goals;
pub use gear::{care, cast, draw, eat, hit, loose, pour, reel, toss, wear};
pub use hands::{bench, dig, heed_alarm, heed_ring, operate, put, touch, work};
pub use ride::{call, engine, follow, handle, join_craft, lift, on_a_lift, ride, unrail};
pub use talk::{call_helper, forget_old_talk, helper, order, say, speak, talk};
use finds::{angled, rattle};
use talk::told;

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

pub fn strike(s: &mut GameState, damage: f32, _from: V3, cause: Cause) {
    if s.vitals.survival && s.vitals.dead.is_none() && damage > 0.0 {
        s.vitals.hurt(damage, cause);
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

/// One step of everything outside the own player.
pub fn step(s: &mut GameState) {
    let now = anyos_std::sys::uptime_ms();
    let hour = crate::clock::hour(now);
    let pos = place(s);
    let (yaw, pitch) = (s.player.yaw, s.player.pitch);
    s.shake = (s.shake - STEP * 1.6).max(0.0);
    s.struck = (s.struck - STEP * 2.0).max(0.0);
    rattle(s);
    let mut session = core::mem::replace(&mut s.session, Session::Alone);
    let mut effects = Vec::new();
    let mut people = alloc::vec![Person { id: HOST, pos, ahead: turned(yaw), hand: s.inventory.selected_block().unwrap_or(block::AIR), mortal: s.vitals.survival && s.vitals.dead.is_none() && !crate::theatre::reads(s) }];
    s.sim.hour = hour;
    s.sim.shielded.clear();
    s.sim.shielded.extend(s.vitals.suit.then_some(HOST));
    s.sim.armoured.clear();
    s.sim.armoured.extend(s.vitals.armour.then_some(HOST));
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
            s.sim.armoured.extend(server.armoured());
        }
        Session::Alone => {}
    }
    effects.extend(s.sim.step(&people, crate::rest::dark(hour), STEP));
    if s.sim.gale.warns(pos) {
        say(s, "", t("The storm shakes what has no hold. Prop it up or keep away!"));
    }
    let inventory = &mut s.inventory;
    if s.vitals.dead.is_none() {
        s.sim.bodies.collect(pos, STEP, |id| inventory.add_block(id));
    }
    for effect in &effects {
        match *effect {
            Effect::Strike { person: HOST, damage, from, cause } => strike(s, damage, from, cause),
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
                strike(s, hit.speed * 1.5, hit.pos, Cause::Debris);
            }
            _ => {}
        }
    }
    console::serve(s, &mut session);
    if let Session::Host { server, .. } = &mut session {
        let me = Look { id: HOST, pos, yaw, pitch, gear: s.vitals.outfit(), bed: server.vigil.bed(HOST) };
        server.step(&mut s.sim, &effects, Some(me), hour, STEP);
        if core::mem::take(&mut server.morning) {
            crate::clock::set_day(server.day_seconds, crate::rest::MORNING);
        }
        crate::theatre::serve(s, server);
        let (lies, night) = server.night(HOST);
        crate::slumber::hear(s, lies, night);
        for (name, notice) in core::mem::take(&mut server.news) {
            match notice {
                Notice::Joined => say(s, "", &tf("{} joined", &[&name])),
                Notice::Left => say(s, "", &tf("{} has left", &[&name])),
                Notice::Said(text) => say(s, &name, &text),
                Notice::Died(cause) => crate::death::tell(s, &name, cause),
            }
        }
    }
    s.session = session;
}
