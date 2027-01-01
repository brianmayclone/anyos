//! Ears of the player: follows what happens around and mixes it. No event
//! has to be announced by the rules, most of it shows in the world itself.

pub mod lips;
pub mod sounds;
pub(crate) mod recording;
mod soundtrack;
mod output;

use alloc::vec::Vec;

use anyos_std::audio;
use libsynth::{Layer, Mixer, Place};

use crate::block;
use crate::life::Species;
use crate::math::*;
use crate::reactor::Alarm;
use crate::player::{floor, EYE_HEIGHT};
use crate::state::{AppMode, GameState};

/// Frames kept ready, a tenth of a second.
const AHEAD: usize = 4800;
/// Way between two steps.
const PACE: f32 = 2.1;

pub struct Sound {
    pub(crate) mixer: output::Output,
    pub(crate) talk: crate::voices::Talk,
    score: soundtrack::Score,
    ahead: usize,
    ready: Vec<i16>,
    pub random: Random,
    available: bool,
    look_again: u32,
    /// Where the ears are and what is right of them.
    pos: V3,
    right: V3,
    walked: f32,
    last: V3,
    fell: f32,
    swims: bool,
    /// Blows heard so far, see `Swing::met`.
    met: u32,
    /// Doors and lids that move at the moment.
    doors: Vec<([i32; 3], crate::block::Id)>,
    struck: f32,
    flash: f32,
    thunder: Option<(u32, f32)>,
    owned: u32,
    /// Steps and time since the last hit of the creatures nearby.
    known: Vec<(u32, i32, f32, bool)>,
    /// Crafts in earshot.
    crafts: Vec<Heard>,
    /// Vehicles on rails: number, way since the last blow and joint, whistle.
    cars: Vec<(u32, f32, f32, bool)>,
    look_around: u32,
    water: f32,
    fire: f32,
    /// Part of the sky that is covered above the player.
    inside: f32,
    /// How much rock gives sounds back, 0 to 1.
    hall: f32,
    /// What a radiation counter would show here.
    pub rays: f32,
    /// Where the ears were when crickets last heard steps, and when.
    crept: V3,
    moved: u32,
    then: u32,
    playing: bool,
}

/// What the ears remember of a craft.
#[derive(Clone, Copy)]
struct Heard {
    id: u32,
    at: V3,
    speed: f32,
    /// Way since the last jolt or creak.
    way: f32,
    floats: bool,
}

/// How far crafts are heard.
const EARSHOT: f32 = 40.0;

impl Sound {
    pub fn new() -> Self {
        let now = anyos_std::sys::uptime_ms();
        Self {
            mixer: output::open(now),
            talk: Default::default(),
            score: Default::default(),
            ahead: AHEAD,
            ready: Vec::new(),
            random: Random(now | 1),
            available: audio::audio_is_available(),
            look_again: now,
            pos: [0.0; 3],
            right: [1.0, 0.0, 0.0],
            walked: 0.0,
            last: [0.0; 3],
            fell: 0.0,
            swims: false,
            met: 0,
            doors: Vec::new(),
            struck: 0.0,
            flash: 0.0,
            thunder: None,
            owned: 0,
            known: Vec::new(),
            crafts: Vec::new(),
            cars: Vec::new(),
            look_around: now,
            water: 0.0,
            fire: 0.0,
            inside: 0.0,
            hall: 0.0,
            rays: 0.0,
            crept: [0.0; 3],
            moved: now,
            then: now,
            playing: false,
        }
    }

    /// Something close to the ears.
    pub fn near(&mut self, sound: &[Layer], volume: f32) {
        let speed = 1.0 + self.random.around(0.08);
        self.play(sound, Place { volume, side: 0.0, speed });
    }

    /// Something in the world. `reach` is where it has half its volume.
    pub fn at(&mut self, sound: &[Layer], pos: V3, volume: f32, reach: f32) {
        let way = sub(pos, self.pos);
        let far = length(way);
        let volume = volume / (1.0 + (far / reach) * (far / reach));
        if volume < 0.012 {
            return;
        }
        let side = dot(way, self.right) / far.max(1.0);
        let speed = 1.0 + self.random.around(0.1);
        self.play(sound, Place { volume, side, speed });
    }

    /// A note in the world that has to be in tune.
    pub fn note(&mut self, sound: &[Layer], pos: V3, volume: f32, reach: f32, speed: f32) {
        let way = sub(pos, self.pos);
        let far = length(way);
        let volume = volume / (1.0 + (far / reach) * (far / reach));
        self.play(sound, Place { volume, side: dot(way, self.right) / far.max(1.0), speed });
    }

    /// Halls and passages give everything back, later and duller.
    fn play(&mut self, sound: &[Layer], place: Place) {
        self.mixer.borrow_mut().play(sound, place);
        if self.hall < 0.15 {
            return;
        }
        for (late, share, side) in [(0.13, 0.3, -0.5), (0.31, 0.17, 0.6), (0.58, 0.08, -0.2)] {
            let volume = place.volume * share * self.hall;
            if volume < 0.012 {
                break;
            }
            let late = late * (0.55 + self.hall * 0.6);
            let back: Vec<Layer> = sound.iter().map(|l| Layer { delay: l.delay + late, band: (l.band.0, l.band.1.min(2600.0)), attack: l.attack + 0.008, ..*l }).collect();
            self.mixer.borrow_mut().play(&back, Place { volume, side: (place.side * 0.4 + side).clamp(-1.0, 1.0), ..place });
        }
    }

    pub fn explosion(&mut self, pos: V3) {
        self.at(sounds::EXPLOSION, pos, 1.3, 22.0);
    }

    /// Hand over what the device can take.
    fn pump(&mut self, now: u32) {
        if now.wrapping_sub(self.look_again) > 4000 {
            self.look_again = now;
            self.available = audio::audio_is_available();
        }
        if !self.available {
            return;
        }
        #[cfg(all(feature = "native", not(target_family = "wasm")))]
        if self.mixer.running() {
            return;
        }
        output::pump(&mut self.mixer.borrow_mut(), &mut self.ready, self.ahead);
    }
}

/// Listen to the world for one picture.
pub fn tick(s: &mut GameState) {
    let now = anyos_std::sys::uptime_ms();
    let mut a = core::mem::replace(&mut s.sound, None);
    if let Some(a) = &mut a {
        let volume = s.settings.volume as f32 / 100.0;
        a.mixer.borrow_mut().volume = volume * volume * 1.4;
        let dt = (now.wrapping_sub(a.then) as f32 / 1000.0).min(0.2);
        // Without a thread that mixes, as in browsers, slow pictures need more
        // sound ahead. Fast ones keep the short queue.
        if cfg!(feature = "native") {
            a.ahead = libsynth::lookahead(a.ahead, now.wrapping_sub(a.then));
        }
        a.then = now;
        if s.in_world {
            listen(a, s, now, dt);
        } else {
            a.playing = false;
            for (slot, noise) in [sounds::HULL, sounds::ROLL, sounds::HISS] {
                a.mixer.borrow_mut().ambience(slot, noise, 0.0, 0.0);
            }
            s.sim.bodies.heard.clear();
            surroundings(a, s, 0.5);
        }
        a.score.tick(s, now, a.available, &a.mixer);
        a.pump(now);
    }
    s.sound = a;
}

fn listen(a: &mut Sound, s: &mut GameState, now: u32, dt: f32) {
    let (x, y, z) = s.player.position();
    let foot = [x, y, z];
    a.pos = [x, y + EYE_HEIGHT, z];
    let (sy, cy) = sin_cos(s.player.yaw);
    a.right = [cy, 0.0, sy];
    let owned = s.inventory.counts_snapshot().iter().map(|&n| n as u32).sum();
    let begins = !a.playing || length(sub(foot, a.last)) > 6.0;
    a.playing = true;
    if begins {
        // Another world or a jump to another place.
        (a.last, a.owned, a.fell) = (foot, owned, 0.0);
        a.swims = at_block(s, [x, y + 0.3, z]) == block::WATER;
        a.known.clear();
        a.crafts.clear();
        a.look_around = now;
        s.sim.bodies.heard.clear();
    }
    let still = s.app_mode != AppMode::InGame && !s.session.online();
    if !still {
        walk(a, s, foot, dt);
        creatures(a, s, dt);
        crafts(a, s, begins, dt);
        dig(a, s);
        doors(a, s);
        for (id, pos, amount) in core::mem::take(&mut s.sim.bodies.heard) {
            a.at(sounds::material(id).smash, pos, (amount as f32 / 14.0).clamp(0.35, 1.0), 9.0);
        }
        if s.struck > a.struck {
            a.near(sounds::BLOW, 0.9);
        }
        if owned > a.owned {
            a.near(sounds::PICK_UP, 0.6);
        }
        sky(a, s, now, dt);
        let world = &s.sim.world;
        let wheels = world.running.keys().filter(|c| world.get_block(c[0], c[1], c[2]) == block::WATER_WHEEL).map(|c| crate::sim::middle(*c));
        if let Some(pos) = wheels.filter(|p| length(sub(*p, a.pos)) < 18.0).min_by(|p, q| length(sub(*p, a.pos)).total_cmp(&length(sub(*q, a.pos)))) {
            if a.random.unit() < dt * 0.9 {
                let loud = 0.3 + a.random.unit() * 0.35;
                a.at(sounds::CREAK, pos, loud, 6.0);
            }
        }
        plant(a, s, dt);
        let near = s.renderer.fires.iter().map(|f| (length(sub(*f, a.pos)), *f)).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, pos)) = near.filter(|n| n.0 < 24.0) {
            if a.random.unit() < dt * 5.0 {
                let loud = 0.25 + a.random.unit() * 0.6;
                a.at(sounds::CRACKLE, pos, loud, 6.0);
            }
        }
    }
    if still {
        for (slot, noise) in [sounds::HULL, sounds::ROLL, sounds::HISS] {
            a.mixer.borrow_mut().ambience(slot, noise, 0.0, 0.0);
        }
    }
    (a.struck, a.owned, a.last) = (s.struck, owned, foot);
    if now.wrapping_sub(a.look_around) < 1 << 31 {
        a.look_around = now.wrapping_add(400);
        look_around(a, s);
    }
    surroundings(a, s, if still { 0.4 } else { 1.0 });
}

/// Turbines, the counter in the bag, and the horn of a reactor in danger.
fn plant(a: &mut Sound, s: &GameState, dt: f32) {
    let turning = s.sim.world.power.iter().filter(|p| *p.1 > 5.0).map(|(c, _)| crate::sim::middle(*c));
    if let Some(pos) = turning.min_by(|p, q| length(sub(*p, a.pos)).total_cmp(&length(sub(*q, a.pos)))) {
        if a.random.unit() < dt * 6.0 {
            a.at(sounds::WHIRR, pos, 0.35, 7.0);
        }
    }
    let harm = s.sim.reactors.units.iter().filter(|(_, u)| matches!(u.core.alarm(), Alarm::Hot | Alarm::Breaking)).map(|(c, _)| crate::sim::middle(*c)).next();
    if let Some(pos) = harm.filter(|_| a.random.unit() < dt * 1.2) {
        a.at(sounds::HORN, pos, 0.9, 25.0);
    }
    if s.inventory.count(block::COUNTER) > 0 && a.random.unit() < dt * (0.4 + a.rays * 38.0) {
        a.near(sounds::TICK, 0.55);
    }
}

fn at_block(s: &GameState, p: V3) -> block::Id {
    s.sim.world.get_block(floor(p[0]), floor(p[1]), floor(p[2]))
}

/// The own feet.
fn walk(a: &mut Sound, s: &GameState, foot: V3, dt: f32) {
    let moved = sub(foot, a.last);
    let swims = at_block(s, add(foot, [0.0, 0.3, 0.0])) == block::WATER;
    if swims && !a.swims && s.player.seat.is_none() {
        a.near(sounds::SPLASH, (0.35 - a.fell * 0.08).clamp(0.3, 1.0));
    }
    a.swims = swims;
    let grounded = s.player.on_ground();
    let level = length([moved[0], 0.0, moved[2]]);
    if s.player.seat.is_some() {
        // Sits on a craft, which makes its own noise.
        (a.walked, a.fell, a.swims) = (0.0, 0.0, false);
        return;
    }
    if swims {
        a.walked += level;
        if a.walked > PACE * 1.4 {
            a.walked = 0.0;
            a.near(sounds::PADDLE, 0.6);
        }
        a.fell = 0.0;
        return;
    }
    let below = if at_block(s, add(foot, [0.0, 0.05, 0.0])) == block::AIR { at_block(s, add(foot, [0.0, -0.2, 0.0])) } else { at_block(s, add(foot, [0.0, 0.05, 0.0])) };
    let sound = ground(s, below, foot);
    if grounded {
        if a.fell < -5.0 {
            a.near(sound, (-a.fell / 14.0).min(1.0));
            a.walked = 0.0;
        }
        a.walked += level;
        if a.walked > PACE {
            a.walked = 0.0;
            a.near(sound, 0.42);
        }
        a.fell = 0.0;
    } else if dt > 0.0 && !s.player.is_flying() {
        a.fell = a.fell.min(moved[1] / dt);
    }
}

/// What a foot on this block sounds like. Snow covers what lies open.
fn ground(s: &GameState, id: block::Id, at: V3) -> &'static [Layer] {
    let snowy = s.settings.weather && s.sim.weather.snow > 0.35;
    if snowy && matches!(id, block::GRASS | block::DIRT | block::STONE) && s.sim.world.top(floor(at[0]), floor(at[2])) <= floor(at[1]) {
        return sounds::SNOWY;
    }
    sounds::material(id).touch
}

fn creatures(a: &mut Sound, s: &GameState, dt: f32) {
    let known = core::mem::take(&mut a.known);
    for c in &s.sim.life.creatures {
        if length(sub(c.pos, a.pos)) > 32.0 {
            continue;
        }
        let steps = (c.stride / 1.3) as i32;
        let warning = c.species.is_desert() && c.nature.rears && !c.is_down();
        a.known.push((c.id, steps, c.hurt, warning));
        let last = known.iter().find(|k| k.0 == c.id);
        if c.species.is_desert() {
            if last.is_some_and(|k| c.hurt < k.2 && c.hurt < 0.3) {
                a.at(sounds::BLOW, c.pos, 0.8, 8.0);
            }
            if warning && !last.is_some_and(|k| k.3) {
                a.at(sounds::voice(c.species), c.pos, 0.9, 8.0);
            }
            continue;
        }
        let Some(&(_, before, hurt, _)) = last else { continue };
        let voice = sounds::voice(c.species);
        if c.hurt < hurt && c.hurt < 0.3 {
            a.at(sounds::BLOW, c.pos, 0.8, 8.0);
            a.at(voice, c.pos, 1.0, 9.0);
            continue;
        }
        if steps != before && c.grounded {
            let id = at_block(s, add(c.pos, [0.0, -0.2, 0.0]));
            let weight = if matches!(c.species, Species::Hopper | Species::Hen | Species::Spider) { 0.1 } else { 0.3 };
            a.at(ground(s, id, c.pos), c.pos, weight, 5.0);
        }
        // Every one speaks now and then.
        let pause = match c.species {
            Species::Husk => 6.0,
            Species::Helper => 40.0,
            Species::Villager => 18.0,
            // It hisses when it means it, and is quiet else.
            Species::Spider if c.is_down() => continue,
            Species::Spider if c.nature.rears => 0.9,
            Species::Spider if c.nature.angry => 5.0,
            Species::Spider => 60.0,
            Species::Bat if c.roosts() => 90.0,
            Species::Bat => 1.6,
            _ => 22.0,
        };
        if a.random.unit() < dt / pause {
            a.at(voice, c.pos, 0.7, 8.0);
        }
    }
}

/// Rafts and carts. Their speed shows in the way they made since the last
/// picture, so guests hear the same as the host.
fn crafts(a: &mut Sound, s: &GameState, begins: bool, dt: f32) {
    let before = core::mem::take(&mut a.crafts);
    let (mut hull, mut roll) = ((0.0f32, 0.0f32), (0.0f32, 0.0f32));
    for body in s.sim.bodies.bodies.iter().filter(|b| b.tips.is_none()) {
        let at = add(body.pivot, body.moved);
        let way = sub(at, a.pos);
        let far = length(way);
        if far > EARSHOT || !body.parts.iter().any(|(_, id)| *id == block::HELM) {
            continue;
        }
        let old = before.iter().find(|h| h.id == body.id);
        let mut h = old.copied().unwrap_or(Heard { id: body.id, at, speed: 0.0, way: 0.0, floats: false });
        let gone = length(sub(at, h.at));
        if old.is_none() && !begins {
            a.at(sounds::CAST_OFF, at, 0.8, 7.0);
        }
        if dt > 0.0 && gone < 4.0 {
            // Places of a guest arrive in steps.
            h.speed += (gone / dt - h.speed) * (dt * 5.0).min(1.0);
            h.way += gone;
        }
        h.at = at;
        h.floats = body.parts.iter().any(|(c, _)| at_block(s, body.place(*c)) == block::WATER);
        let near = 1.0 / (1.0 + (far / 7.0) * (far / 7.0));
        let side = dot(way, a.right) / far.max(1.0);
        let loudness = (h.speed / 6.0).min(1.0) * near;
        let louder = if h.floats { &mut hull } else { &mut roll };
        if loudness > louder.0 {
            *louder = (loudness, side);
        }
        if h.way > if h.floats { 5.5 } else { 2.6 } {
            h.way = a.random.unit();
            let (sound, volume) = if h.floats { (sounds::CREAK, 0.7) } else { (sounds::JOLT, 0.45) };
            a.at(sound, at, volume, 7.0);
        }
        a.crafts.push(h);
    }
    // One that was here a moment ago stands still as blocks again.
    for h in before.iter().filter(|_| !begins) {
        if length(sub(h.at, a.pos)) < EARSHOT * 0.5 && !a.crafts.iter().any(|now| now.id == h.id) {
            a.at(sounds::CAST_OFF, h.at, 0.6, 7.0);
        }
    }
    let hiss = trains(a, s, &mut roll, dt);
    let (slot, noise) = sounds::HISS;
    a.mixer.borrow_mut().ambience(slot, noise, hiss.0 * 0.12, hiss.1 * 0.7);
    let (slot, noise) = sounds::HULL;
    a.mixer.borrow_mut().ambience(slot, noise, hull.0 * 0.5, hull.1 * 0.7);
    let (slot, noise) = sounds::ROLL;
    a.mixer.borrow_mut().ambience(slot, noise, roll.0 * 0.9, roll.1 * 0.7);
}

/// Trains: blows with the turn of the wheels, joints of the track, whistles.
/// Returns how loud steam hisses, and raises the noise of wheels in `roll`.
fn trains(a: &mut Sound, s: &GameState, roll: &mut (f32, f32), dt: f32) -> (f32, f32) {
    let before = core::mem::take(&mut a.cars);
    let mut hiss = (0.0f32, 0.0f32);
    for car in &s.sim.rails.seen {
        let way = sub(car.pos, a.pos);
        let far = length(way);
        // A whistle carries far.
        if far > EARSHOT * 3.0 {
            continue;
        }
        let mut known = before.iter().find(|k| k.0 == car.id).copied().unwrap_or((car.id, 0.0, 0.0, false));
        let speed = car.speed.abs();
        known.1 += speed * dt;
        known.2 += speed * dt;
        let near = 1.0 / (1.0 + (far / 8.0) * (far / 8.0));
        let side = dot(way, a.right) / far.max(1.0);
        if car.kind == block::LOCO {
            // Fast blows run into each other, every second one is left out.
            if known.1 > if speed > 6.0 { 1.0 } else { 0.55 } {
                known.1 = 0.0;
                a.at(sounds::CHUFF, car.pos, if car.works { 0.85 } else { 0.22 }, 13.0);
            }
            if car.whistles && !known.3 {
                a.at(sounds::WHISTLE, car.pos, 0.9, 42.0);
            }
            let loudness = car.steam * near * if speed < 1.0 { 1.0 } else { 0.4 };
            if loudness > hiss.0 {
                hiss = (loudness, side);
            }
        }
        if car.kind == block::EXPRESS && car.whistles && !known.3 {
            a.at(sounds::TRAIN_HORN, car.pos, 0.9, 42.0);
        }
        if known.2 > 4.0 {
            known.2 -= 4.0;
            a.at(sounds::CLACK, car.pos, 0.2 + (speed / 12.0).min(1.0) * 0.3, 8.0);
        }
        known.3 = car.whistles;
        let loudness = (speed / 10.0).min(1.0) * near;
        if loudness > roll.0 {
            *roll = (loudness, side);
        }
        a.cars.push(known);
    }
    hiss
}

/// Doors and gates sound where they are, whoever moves them.
fn doors(a: &mut Sound, s: &GameState) {
    let now: Vec<_> = s.sim.world.swinging.iter().map(|d| (d.0, d.1)).collect();
    let before = core::mem::take(&mut a.doors);
    for &(at, id) in now.iter().filter(|d| !before.contains(d)) {
        if block::set(id).is_some_and(|d| matches!(d.item, block::DOOR | block::PADDOCK) && !d.second) {
            a.at(sounds::material(id).touch, crate::sim::middle(at), 0.75, 8.0);
        }
    }
    a.doors = now;
}

/// Blows on the block being mined, the last one breaks it.
fn dig(a: &mut Sound, s: &GameState) {
    let grasp = &s.renderer.movers.grasp;
    if core::mem::replace(&mut a.met, grasp.swing.met) != grasp.swing.met {
        let sound = sounds::material(grasp.id);
        let (layers, loud) = if grasp.broke { (sound.smash, 0.55) } else { (sound.touch, 0.75) };
        a.at(layers, crate::sim::middle(grasp.cell), loud, 8.0);
    }
}

fn sky(a: &mut Sound, s: &GameState, now: u32, dt: f32) {
    let w = &s.sim.weather;
    if s.settings.weather && w.flash > a.flash + 0.2 {
        // The brighter the flash the nearer it was.
        let far = (1.4 - w.flash).max(0.1);
        a.thunder = Some((now.wrapping_add((far * 3200.0) as u32), 1.1 - far * 0.6));
    }
    a.flash = w.flash;
    if let Some((when, volume)) = a.thunder.filter(|t| now.wrapping_sub(t.0) < 1 << 31) {
        a.thunder = None;
        let side = a.random.around(1.0);
        let speed = 0.8 + a.random.unit() * 0.35;
        a.mixer.borrow_mut().play(sounds::THUNDER, Place { volume: volume.max(0.3) * (1.0 - a.inside * 0.4), side, speed });
        let _ = when;
    }
    let dark = crate::rest::dark(crate::clock::hour(now));
    let calm = !s.settings.weather || w.fall < 0.15;
    let mild = !s.settings.weather || w.cold() < 0.3;
    if calm && mild && a.inside < 0.7 && a.random.unit() < dt / if dark { 0.7 } else { 4.5 } {
        if dark {
            cricket(a, s, now);
        } else {
            let song = sounds::BIRDS[a.random.next() as usize % 3];
            let volume = (0.35 + a.random.unit() * 0.65) * (1.0 - a.inside);
            let side = a.random.around(1.0);
            let speed = 0.85 + a.random.unit() * 0.35;
            a.mixer.borrow_mut().play(song, Place { volume, side, speed });
        }
    }
    if let Some((pos, _)) = s.renderer.movers.insects.hum(a.pos).filter(|_| a.random.unit() < dt * 2.6) {
        a.at(sounds::HUM, pos, 0.3, 3.0);
    }
    let angry = s.sim.plants.bees.angry.iter().map(|b| crate::sim::middle(b.0)).find(|p| length(sub(*p, a.pos)) < 14.0);
    if let Some(pos) = angry.filter(|_| a.random.unit() < dt * 1.6) {
        a.at(sounds::SWARM, pos, 0.8, 6.0);
    }
    if a.fire > 0.05 && a.random.unit() < dt * 5.0 {
        let volume = a.fire * a.random.unit();
        a.near(sounds::CRACKLE, volume);
    }
}

/// One cricket sings from its place in the grass. Those near somebody who
/// walks are silent, and stay so for a while.
fn cricket(a: &mut Sound, s: &GameState, now: u32) {
    let (sin, cos) = sin_cos(a.random.unit() * core::f32::consts::TAU);
    let far = 5.0 + a.random.unit() * 17.0;
    // Everyone has a place of its own.
    let [x, z] = [a.pos[0] + cos * far, a.pos[2] + sin * far].map(|v| (floor(v).div_euclid(4)) * 4 + 2);
    let y = s.sim.world.top(x, z);
    let pos = [x as f32, y as f32 + 1.0, z as f32];
    let near = length(sub(pos, a.pos));
    if length(sub(a.pos, a.crept)) > 1.5 {
        (a.crept, a.moved) = (a.pos, now);
    }
    let hush = if now.wrapping_sub(a.moved) < 5000 { 9.0 } else { 3.5 };
    if s.sim.world.get_block(x, y, z) == block::GRASS && near > hush {
        let volume = (0.45 + a.random.unit() * 0.55) * (1.0 - a.inside);
        a.at(sounds::CRICKET, pos, volume, 12.0);
    }
}

/// Water, fire and roofs near the player.
fn look_around(a: &mut Sound, s: &GameState) {
    let world = &s.sim.world;
    let [x, y, z] = [floor(a.pos[0]), floor(a.pos[1]), floor(a.pos[2])];
    let (mut water, mut fire, mut covered, mut seen) = (0.0f32, 0.0f32, 0, 0);
    for dx in (-8..=8).step_by(2) {
        for dz in (-8..=8).step_by(2) {
            let near = 1.0 / (1.0 + (dx * dx + dz * dz) as f32 * 0.06);
            for dy in [-3, -2, -1, 0] {
                // Only an open surface makes waves.
                if world.get_block(x + dx, y + dy, z + dz) == block::WATER && world.get_block(x + dx, y + dy + 1, z + dz) == block::AIR {
                    water = water.max(near);
                }
            }
        }
    }
    for dx in -3..=3 {
        for dz in -3..=3 {
            seen += 1;
            covered += (world.top(x + dx, z + dz) > y) as i32;
            for dy in -2..=2 {
                if matches!(world.get_block(x + dx, y + dy, z + dz), block::TORCH | block::LAVA) {
                    fire = fire.max(1.0 / (1.0 + (dx * dx + dy * dy + dz * dz) as f32 * 0.35));
                }
            }
        }
    }
    for f in &s.renderer.fires {
        let way = sub(*f, a.pos);
        fire = fire.max(1.6 / (1.0 + dot(way, way) * 0.05));
    }
    // Hidden stone moves the needle a little, a core a lot.
    a.rays = (s.sim.reactors.rays(a.pos) + crate::sim::science::sense(world, a.pos) * 0.3).min(1.0);
    (a.water, a.fire, a.inside) = (water, fire, covered as f32 / seen as f32);
    // Only rock answers, and only from some way off.
    a.hall = if a.inside > 0.9 && crate::life::spider::buried(world, a.pos) {
        let ways = [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1], [0, 1, 0], [1, 0, 1], [-1, 0, -1]];
        let far = ways.map(|w| (1..20).find(|d| world.is_solid(x + w[0] * d, y + w[1] * d, z + w[2] * d)).unwrap_or(20));
        (far.iter().sum::<i32>() as f32 / 56.0).min(1.0)
    } else {
        0.0
    };
}

fn surroundings(a: &mut Sound, s: &GameState, loud: f32) {
    let w = &s.sim.weather;
    let (fall, flakes, cloud) = if s.settings.weather { (w.fall, w.flakes, w.cloud) } else { (0.0, 0.0, 0.1) };
    let open = if s.in_world { 1.0 - a.inside * 0.75 } else { 1.0 };
    let below = s.in_world && at_block(s, a.pos) == block::WATER;
    let air = if below { 0.15 } else { open } * loud;
    let height = if s.in_world { ((a.pos[1] - 72.0) / 40.0).clamp(0.0, 0.5) } else { 0.1 };
    let deep = if below { 1.4 } else if s.in_world && a.inside > 0.9 && a.pos[1] < 60.0 { 0.8 } else { 0.0 };
    let set = |m: &mut Mixer, (slot, noise), volume| m.ambience(slot, noise, volume, 0.0);
    set(&mut a.mixer.borrow_mut(), sounds::RAIN, fall * (1.0 - flakes) * 0.42 * air);
    set(&mut a.mixer.borrow_mut(), sounds::WIND, (0.12 + cloud * 0.3 + fall * 0.35 + height) * air);
    set(&mut a.mixer.borrow_mut(), sounds::WATER, if s.in_world { a.water * 0.2 * air } else { 0.0 });
    set(&mut a.mixer.borrow_mut(), sounds::DEEP, deep * loud);
    set(&mut a.mixer.borrow_mut(), sounds::FIRE, if s.in_world { a.fire * 0.3 * loud } else { 0.0 });
}
