//! Ships, engines, wagons and lifts: getting on, steering, looking from there
//! and getting off.

use anyos_std::i18n::t;
use crate::{block, player};
use crate::math::*;
use crate::net::protocol::ToServer;
use crate::net::server::{HOST, turned};
use crate::physics::Cell;
use crate::physics::train::{Call, Seen, Use};
use crate::state::GameState;
use super::entry::refuse;
use super::{Session, own, place, say};

/// Take the wheel. The bow is where the player looks.
pub(super) fn board(s: &mut GameState, at: Cell) {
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

/// Sit down on the bench at the lake and look over the water.
pub(super) fn sit(s: &mut GameState, at: Cell) {
    if s.player.seat.is_some() {
        return;
    }
    match &mut s.session {
        Session::Guest { client, .. } => client.send(ToServer::Touch(at)),
        _ if s.sim.sit(HOST, at) => {}
        _ => return,
    }
    (s.player.yaw, s.player.pitch) = (core::f32::consts::PI, 0.1);
}

/// Whether the own seat is the one at the lake.
pub fn rests(s: &GameState) -> bool {
    let cove = s.sim.world.lines.cove();
    s.player.seat.is_some_and(|(at, _)| cove.is_some_and(|c| c.sits(at).is_some()))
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
            let [x, y, z] = crate::physics::hull::alight(&s.sim.world, &s.sim.rails.seen, at);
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
            if s.sim.world.lines.cove().is_some_and(|c| c.sits(at).is_some()) {
                s.player.seat = Some((at, course));
                return;
            }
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
    if is_loco(s, car) && crate::theatre::cold(s, car) {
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
    if is_loco(s, car) && crate::theatre::cold(s, car) {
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

/// Tie the animals on the own rope to a fence. False without one.
pub(super) fn moor(s: &mut GameState, at: Cell) -> bool {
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
