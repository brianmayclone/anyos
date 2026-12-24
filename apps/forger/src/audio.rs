//! Ears of the player: follows what happens around and mixes it. No event
//! has to be announced by the rules, most of it shows in the world itself.

pub mod sounds;

use alloc::vec::Vec;

use anyos_std::audio;
use libsynth::{Layer, Mixer, Place};

use crate::block;
use crate::life::Species;
use crate::math::*;
use crate::player::{floor, EYE_HEIGHT};
use crate::state::{AppMode, GameState};

/// Frames kept ready, a tenth of a second.
const AHEAD: usize = 4800;
/// Way between two steps.
const PACE: f32 = 2.1;

pub struct Sound {
    mixer: Mixer,
    ready: Vec<i16>,
    random: Random,
    available: bool,
    look_again: u32,
    /// Where the ears are and what is right of them.
    pos: V3,
    right: V3,
    walked: f32,
    last: V3,
    fell: f32,
    swims: bool,
    tap: f32,
    struck: f32,
    flash: f32,
    thunder: Option<(u32, f32)>,
    owned: u32,
    /// Steps and time since the last hit of the creatures nearby.
    known: Vec<(u32, i32, f32)>,
    look_around: u32,
    water: f32,
    fire: f32,
    /// Part of the sky that is covered above the player.
    inside: f32,
    then: u32,
    playing: bool,
}

impl Sound {
    pub fn new() -> Self {
        let now = anyos_std::sys::uptime_ms();
        Self {
            mixer: Mixer::new(now),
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
            tap: 0.0,
            struck: 0.0,
            flash: 0.0,
            thunder: None,
            owned: 0,
            known: Vec::new(),
            look_around: now,
            water: 0.0,
            fire: 0.0,
            inside: 0.0,
            then: now,
            playing: false,
        }
    }

    /// Something close to the ears.
    pub fn near(&mut self, sound: &[Layer], volume: f32) {
        let speed = 1.0 + self.random.around(0.08);
        self.mixer.play(sound, Place { volume, side: 0.0, speed });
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
        self.mixer.play(sound, Place { volume, side, speed });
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
        if self.ready.is_empty() && !self.mixer.silent() {
            let frames = AHEAD.saturating_sub(audio::audio_pending_frames() as usize).min(4096);
            if frames >= 256 {
                self.ready.resize(frames * 2, 0);
                self.mixer.render(&mut self.ready);
            }
        }
        if !self.ready.is_empty() {
            // Samples are little endian in memory already.
            let bytes = unsafe { core::slice::from_raw_parts(self.ready.as_ptr().cast::<u8>(), self.ready.len() * 2) };
            let taken = audio::audio_write(bytes) as usize;
            self.ready.drain(..(taken / 4 * 2).min(self.ready.len()));
        }
    }
}

/// Listen to the world for one picture.
pub fn tick(s: &mut GameState) {
    let now = anyos_std::sys::uptime_ms();
    let mut a = core::mem::replace(&mut s.sound, None);
    if let Some(a) = &mut a {
        let volume = s.settings.volume as f32 / 100.0;
        a.mixer.volume = volume * volume * 1.4;
        let dt = (now.wrapping_sub(a.then) as f32 / 1000.0).min(0.2);
        a.then = now;
        if s.in_world {
            listen(a, s, now, dt);
        } else {
            a.playing = false;
            s.sim.bodies.heard.clear();
            surroundings(a, s, 0.5);
        }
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
        a.look_around = now;
        s.sim.bodies.heard.clear();
    }
    let still = s.app_mode != AppMode::InGame && !s.session.online();
    if !still {
        walk(a, s, foot, dt);
        creatures(a, s, dt);
        dig(a, s, dt);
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
    }
    (a.struck, a.owned, a.last) = (s.struck, owned, foot);
    if now.wrapping_sub(a.look_around) < 1 << 31 {
        a.look_around = now.wrapping_add(400);
        look_around(a, s);
    }
    surroundings(a, s, if still { 0.4 } else { 1.0 });
}

fn at_block(s: &GameState, p: V3) -> u8 {
    s.sim.world.get_block(floor(p[0]), floor(p[1]), floor(p[2]))
}

/// The own feet.
fn walk(a: &mut Sound, s: &GameState, foot: V3, dt: f32) {
    let moved = sub(foot, a.last);
    let swims = at_block(s, add(foot, [0.0, 0.3, 0.0])) == block::WATER;
    if swims && !a.swims {
        a.near(sounds::SPLASH, (0.35 - a.fell * 0.08).clamp(0.3, 1.0));
    }
    a.swims = swims;
    let grounded = libphysics_client::is_on_ground(s.player.body_id);
    let level = length([moved[0], 0.0, moved[2]]);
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
fn ground(s: &GameState, id: u8, at: V3) -> &'static [Layer] {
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
        a.known.push((c.id, steps, c.hurt));
        let Some(&(_, before, hurt)) = known.iter().find(|k| k.0 == c.id) else { continue };
        let voice = sounds::voice(c.species);
        if c.hurt < hurt && c.hurt < 0.3 {
            a.at(sounds::BLOW, c.pos, 0.8, 8.0);
            a.at(voice, c.pos, 1.0, 9.0);
            continue;
        }
        if steps != before && c.grounded {
            let id = at_block(s, add(c.pos, [0.0, -0.2, 0.0]));
            let weight = if c.species == Species::Hopper { 0.12 } else { 0.3 };
            a.at(ground(s, id, c.pos), c.pos, weight, 5.0);
        }
        // Every one speaks now and then.
        let pause = match c.species {
            Species::Husk => 6.0,
            Species::Helper => 40.0,
            Species::Villager => 18.0,
            _ => 22.0,
        };
        if a.random.unit() < dt / pause {
            a.at(voice, c.pos, 0.7, 8.0);
        }
    }
}

/// Blows on the block being mined.
fn dig(a: &mut Sound, s: &GameState, dt: f32) {
    a.tap -= dt;
    if let Some(target) = s.mining_target.filter(|_| s.mining_progress > 0.0) {
        if a.tap <= 0.0 {
            a.tap = 0.24;
            a.at(sounds::material(target.block_id).touch, crate::sim::middle([target.x, target.y, target.z]), 0.75, 8.0);
        }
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
        a.mixer.play(sounds::THUNDER, Place { volume: volume.max(0.3) * (1.0 - a.inside * 0.4), side, speed });
        let _ = when;
    }
    let dark = crate::render::dark(crate::render::hour(now));
    let calm = !s.settings.weather || w.fall < 0.15;
    let mild = !s.settings.weather || w.cold() < 0.3;
    if calm && mild && a.inside < 0.7 && a.random.unit() < dt / if dark { 1.6 } else { 4.5 } {
        let song = if dark { sounds::CRICKET } else { sounds::BIRDS[a.random.next() as usize % 3] };
        let volume = (0.35 + a.random.unit() * 0.65) * (1.0 - a.inside);
        let side = a.random.around(1.0);
        let speed = 0.85 + a.random.unit() * 0.35;
        a.mixer.play(song, Place { volume, side, speed });
    }
    if a.fire > 0.05 && a.random.unit() < dt * 5.0 {
        let volume = a.fire * a.random.unit();
        a.near(sounds::CRACKLE, volume);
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
                if world.get_block(x + dx, y + dy, z + dz) == block::TORCH {
                    fire = fire.max(1.0 / (1.0 + (dx * dx + dy * dy + dz * dz) as f32 * 0.35));
                }
            }
        }
    }
    (a.water, a.fire, a.inside) = (water, fire, covered as f32 / seen as f32);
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
    set(&mut a.mixer, sounds::RAIN, fall * (1.0 - flakes) * 0.42 * air);
    set(&mut a.mixer, sounds::WIND, (0.12 + cloud * 0.3 + fall * 0.35 + height) * air);
    set(&mut a.mixer, sounds::WATER, if s.in_world { a.water * 0.2 * air } else { 0.0 });
    set(&mut a.mixer, sounds::DEEP, deep * loud);
    set(&mut a.mixer, sounds::FIRE, if s.in_world { a.fire * 0.3 * loud } else { 0.0 });
}
