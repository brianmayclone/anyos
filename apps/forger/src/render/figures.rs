//! Players and people of the villages, and who is drawn by which module.

use super::faces::Look;
use super::flesh::Stand;
use super::footing::Walker;
use super::movers::Movers;
use crate::sim::beds::Berth;
use crate::survival::Outfit;
use crate::block;
use crate::life::{Creature, Species};
use crate::math::*;
use crate::session::Shown;
use crate::textures::{DARK, FUR, HAIR, SHIRT, SKIN, STRAW, TROUSERS, WOOL};

/// What somebody does with arms and legs.
#[derive(Clone, Copy)]
enum Pose {
    Walks,
    /// Height of the aim and how far the string is drawn.
    Aims(f32, f32),
    /// The beat of the legs, with fins on them or not.
    Swims(f32, bool),
    Sleeps(Berth),
    /// On a bench, with a rod in the hands.
    Sits,
}

/// How far a swimmer leans forward, in radians.
const LEAN: f32 = 1.2;

/// Where somebody breathes who swims at this place.
pub fn mouth(pos: V3, ahead: V3) -> V3 {
    let (s, c) = sin_cos(LEAN);
    add(pos, add([0.0, 1.25 + 0.55 * c + 0.05, 0.0], scale(ahead, 0.55 * s + 0.2)))
}

impl Movers {
    pub fn creature(&mut self, c: &Creature, now: u32) {
        if c.is_animal() {
            return self.beast(c, now);
        }
        let share = self.footing.swing(Walker::Creature(c.id), c.stride, now);
        match c.species {
            Species::Husk => self.husk(c, share, now),
            Species::Villager => {
                let n = c.master;
                self.human(c.pos, c.ahead, (c.stride, share), 0.0, SHIRT + ((n & 255) % 5) as block::Id, Some(apron(n >> 8)), Look::of(n & 255), c.hurt < 0.25, Pose::Walks);
            }
            _ => self.helper(c, share, now),
        }
    }

    pub fn person(&mut self, p: &Shown, pull: f32, swims: bool, now: u32) {
        let share = self.footing.swing(Walker::Person(p.id), p.stride, now);
        // Everybody wears another shirt.
        self.human(p.pos, crate::net::server::turned(p.yaw), (p.stride, share), -p.pitch * 0.7, if p.gear == Outfit::Diving { DARK } else if p.gear == Outfit::Suit { SHIRT + 2 } else { SHIRT + (p.id % 5) as block::Id }, None, Look { covered: p.gear == Outfit::Suit, ..Look::default() }, false, if swims { Pose::Swims((now % 1_000_000) as f32 * 0.0021 + p.id as f32, p.gear == Outfit::Diving) } else if self.bench.is_some_and(|c| c.sits(p.pos).is_some()) { Pose::Sits } else if pull > 0.0 { Pose::Aims(-p.pitch, pull) } else { Pose::Walks });
        if p.gear != Outfit::None {
            let (nod, sides) = (-p.pitch * 0.7, if length(sub(p.pos, self.eye)) < 14.0 { 14 } else { 7 });
            let on = Stand { pos: p.pos, turn: Turn::facing(crate::net::server::turned(p.yaw)), size: 1.0, hurt: false, sides };
            let (on, nod) = if swims { (lying(on), nod + LEAN * 0.8) } else { (on, nod) };
            match p.gear {
                Outfit::Suit => self.suit(&on, nod),
                Outfit::Chitin => self.armour(&on, nod),
                _ => self.diving_gear(&on, nod),
            }
        }
    }

    /// Somebody in bed, without the gear.
    pub fn sleeper(&mut self, p: &Shown, berth: Berth, now: u32) {
        self.human(berth.feet, crate::net::server::turned(p.yaw), (0.0, 0.0), 0.0, SHIRT + (p.id % 5) as block::Id, None, Look::default(), false, Pose::Sleeps(berth));
        let on = Stand { pos: berth.feet, turn: Turn::facing([0.0, 0.0, -1.0]), size: 1.0, hurt: false, sides: 14 };
        self.blanket(&super::sleepers::on_the_back(on, &berth), now, p.id);
    }

    /// With an apron of this material, somebody of a village.
    #[allow(clippy::too_many_arguments)]
    fn human(&mut self, pos: V3, ahead: V3, (stride, share): (f32, f32), nod: f32, shirt: block::Id, apron: Option<block::Id>, look: Look, hurt: bool, pose: Pose) {
        let far = length(sub(pos, self.eye));
        let on = Stand { pos, turn: Turn::facing(ahead), size: 1.0, hurt, sides: super::detail::sides(far) };
        let (on, nod, stride) = if let Pose::Swims(beat, _) = pose { (lying(on), nod + LEAN * 0.8, beat) } else { (on, nod, stride) };
        let on = if let Pose::Sleeps(berth) = pose { super::sleepers::on_the_back(on, &berth) } else { on };
        // Whoever wears diving gear is in black rubber from head to foot.
        let (look, arms, trousers) = if shirt == DARK { (Look { hair: DARK, ..Look::default() }, DARK, DARK) } else if look.covered { (look, DARK, SHIRT + 2) } else { (look, SKIN, TROUSERS) };
        let swims = matches!(pose, Pose::Swims(..));
        let phase = if swims { stride * 3.0 } else { stride * core::f32::consts::TAU / 1.2 };
        let share = if swims { 1.0 } else { share };
        let (step, lift) = sin_cos(phase);
        let (step, lift) = (step * share, lift * share);
        // The body goes up and down with the steps and turns a little.
        let up = step.abs() * -0.025;
        let on = Stand { pos: add(on.pos, [0.0, up, 0.0]), ..on };
        self.tube(&on, &[
            ([0.0, 0.84, 0.0], 0.15, 0.11),
            ([0.0, 0.93, 0.0], 0.185, 0.13),
            ([0.0, 1.1, 0.0], 0.175, 0.12),
            ([0.0, 1.28, -0.01], 0.215, 0.14),
            ([0.0, 1.4, 0.0], 0.2, 0.12),
            ([0.0, 1.47, 0.0], 0.095, 0.085),
        ], shirt, 0.0);
        self.tube(&on, &[([0.0, 0.91, 0.0], 0.19, 0.137), ([0.0, 0.96, 0.0], 0.187, 0.135)], DARK, 0.0);
        // A head on a neck. It nods around the neck.
        let (s, c) = sin_cos(nod);
        let head = |x: f32, y: f32, z: f32| [x, 1.46 + y * c - z * s, y * s + z * c];
        self.head(&on, &head, look);
        for side in [-1.0f32, 1.0] {
            // Arms swing against the legs, with a bend in the elbow.
            let mut swing = step * 0.55 * side;
            let mut bend = 0.22 + swing.max(0.0) * 0.5;
            let mut inward = 0.0;
            if swims {
                // Along the body, only a little to steer with.
                (swing, bend, inward) = (step * 0.08 * side - 0.12, 0.1, 0.0);
            }
            if let Pose::Sits = pose {
                (swing, bend, inward) = if side < 0.0 { (0.62, 0.75, 0.13) } else { (0.45, 0.95, 0.02) };
            }
            if let Pose::Aims(up, pull) = pose {
                // One arm holds the bow, the other draws the string.
                (swing, bend, inward) = if side < 0.0 { (1.5 + up, 0.04, 0.17) } else { (1.25 + up - pull * 0.9, 0.3 + pull * 1.9, 0.06) };
            }
            let (s, c) = sin_cos(swing);
            let shoulder = [0.225 * side, 1.37, 0.0];
            let elbow = add(shoulder, [(0.035 - inward) * side, -0.27 * c, -0.27 * s]);
            let (s, c) = sin_cos(swing + bend);
            let below = |k: f32| add(elbow, [-inward * k * side, -0.25 * k * c, -0.25 * k * s]);
            self.tube(&on, &[(add(shoulder, [-0.03 * side, 0.035, 0.0]), 0.05, 0.055), (shoulder, 0.066, 0.074), (elbow, 0.05, 0.052), (below(0.25), 0.052, 0.054)], shirt, 0.0);
            self.tube(&on, &[(below(0.15), 0.04, 0.042), (below(0.9), 0.031, 0.033), (below(1.08), 0.034, 0.045), (below(1.32), 0.018, 0.028)], arms, 0.0);
            // Legs in trousers and boots.
            let swing = -step * side * if swims { 0.3 } else { 0.55 };
            let forward = lift * -side * 0.9 * (step.abs() < 0.98) as u8 as f32;
            let (swing, forward) = if let Pose::Sits = pose { (1.42 + side * 0.03, 1.36) } else { (swing, forward) };
            let hip = [0.095 * side, 0.86, 0.0];
            let widths = [0.092, 0.068, 0.056];
            if swims || matches!(pose, Pose::Sits | Pose::Sleeps(_)) {
                let bend = if matches!(pose, Pose::Sits) { forward } else { 0.0 };
                self.leg(&on, hip, 0.8, widths, swing, bend, [trousers, DARK]);
            } else {
                let cycle = stride / 1.2 + if side < 0. { 0.5 } else { 0. };
                let step = super::flesh::contact(cycle, share, 1.2);
                self.planted(&on, hip, widths, step, up, [trousers, DARK]);
            }
            if let Pose::Swims(_, true) = pose {
                // A fin lags behind the beat of its leg.
                let (s, c) = sin_cos(swing);
                let foot = add([0.095 * side, 0.86, 0.0], [0.0, -0.8 * c, -0.8 * s]);
                let (s, c) = sin_cos(swing - lift * side * 0.45);
                let along = |k: f32| add(foot, [0.02 * side * k, -0.44 * k * c, -0.44 * k * s]);
                self.tube(&on, &[(along(-0.1), 0.06, 0.05), (along(0.1), 0.075, 0.035), (along(0.6), 0.1, 0.014), (along(1.0), 0.115, 0.007)], SHIRT + 2, 0.0);
            }
        }
        if let Some(apron) = apron {
            self.tube(&on, &[([0.0, 0.62, -0.035], 0.17, 0.115), ([0.0, 0.9, -0.02], 0.178, 0.132), ([0.0, 1.12, -0.02], 0.15, 0.115), ([0.0, 1.27, -0.035], 0.12, 0.122)], apron, 0.0);
        }
    }
}

/// Trades are known by their aprons.
fn apron(trade: u32) -> block::Id {
    use crate::life::market::Trade::*;
    match crate::life::market::Trade::from_u8(trade as u8) {
        Some(Baker | Glazier) => WOOL,
        Some(Miner | Smith) => DARK,
        Some(Woodcutter | Herder) => HAIR,
        Some(Mason) => block::CLAY,
        Some(Carpenter) => STRAW,
        Some(Electrician) => TROUSERS,
        _ => FUR,
    }
}

/// Turned from upright to a swimmer, around the middle of the body.
fn lying(on: Stand) -> Stand {
    let [x, up, back] = on.turn.0;
    let (s, c) = sin_cos(LEAN);
    let turn = Turn([x, add(scale(up, c), scale(back, -s)), add(scale(back, c), scale(up, s))]);
    let pos = sub(add(on.pos, [0.0, 1.25, 0.0]), turn.apply([0.0, 1.0, 0.0]));
    Stand { pos, turn, ..on }
}
