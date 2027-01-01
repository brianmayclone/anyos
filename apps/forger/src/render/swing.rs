//! How a pickaxe, an axe or two bare hands move while a block is dug. Every
//! blow meets the block at a fixed part of its progress, the last one breaks
//! it. All places are as seen by the eye: x right, y up, -z ahead.

use crate::block::{self, MaterialKind, ToolKind};
use crate::math::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Held {
    #[default]
    Hands,
    Pick,
    Axe,
}

/// Seconds from one blow to the next, about.
const PACE: f32 = 0.3;
/// Part of a blow that goes into raising the arm.
const RAISE: f32 = 0.66;
/// How high the arms are when nothing is struck.
const REST: f32 = 0.45;
/// Seconds they stay in sight after the last blow.
const LINGER: f32 = 0.3;

/// What is taken in hand for a block.
pub fn held(id: block::Id, tool: ToolKind) -> Held {
    if tool == ToolKind::Hand {
        return Held::Hands;
    }
    match block::material_kind(id) {
        MaterialKind::Wood => Held::Axe,
        MaterialKind::Plant => Held::Hands,
        MaterialKind::Fragile if !matches!(block::item(id), block::GLASS | block::RED_GLASS..=block::AMBER_GLASS | block::STALACTITE..=block::ICICLE | block::CRYSTAL) => Held::Hands,
        _ => Held::Pick,
    }
}

/// Blows until a block breaks that takes so many seconds.
pub fn blows(seconds: f32) -> u32 {
    ((seconds / PACE + 0.5) as u32).max(1)
}

/// Height of the arm within one blow, from contact (0) over raised (1) to the
/// next contact.
pub fn lift(phase: f32) -> f32 {
    if phase < RAISE {
        let t = (phase / RAISE).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    } else {
        let t = ((phase - RAISE) / (1.0 - RAISE)).min(1.0);
        1.0 - t * t
    }
}

/// The block that is being dug.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Work {
    cell: [i32; 3],
    held: Held,
    blows: u32,
    progress: f32,
}

#[derive(Default)]
pub struct Swing {
    work: Option<Work>,
    /// The one of the last picture.
    before: Option<Work>,
    broke: bool,
    pub held: Held,
    /// 0 out of sight, 1 in place.
    pub out: f32,
    /// Heights of the right and the left arm. A tool has only the first.
    pub lifts: [f32; 2],
    /// Where they were when this block began.
    low: [f32; 2],
    idle: f32,
    /// Blows on all blocks before this one, the hands take turns.
    past: u32,
    /// Blows that met something so far, for sounds and chips.
    pub met: u32,
}

impl Swing {
    /// Dug a little further. `seconds` is what the whole block takes.
    pub fn dig(&mut self, cell: [i32; 3], id: block::Id, tool: ToolKind, seconds: f32, progress: f32) {
        self.work = Some(Work { cell, held: held(id, tool), blows: blows(seconds), progress });
        self.broke = progress >= 1.0;
    }

    /// Nothing is dug any more. A block that broke has met its last blow.
    pub fn rest(&mut self) {
        if !self.broke {
            self.work = None;
        }
    }

    /// Whether anything is to be seen.
    pub fn shown(&self) -> bool {
        self.out > 0.0
    }

    pub fn step(&mut self, dt: f32) {
        let Some(work) = self.work else {
            self.before = None;
            self.idle += dt;
            for l in &mut self.lifts {
                *l += (REST - *l) * (dt * 9.0).min(1.0);
            }
            if self.idle > LINGER {
                self.out = (self.out - dt * 4.5).max(0.0);
            }
            return;
        };
        self.idle = 0.0;
        // One thing goes down before the next comes up.
        if self.held != work.held && self.out > 0.0 {
            self.out = (self.out - dt * 11.0).max(0.0);
        } else {
            if self.held != work.held || self.out == 0.0 {
                (self.held, self.lifts) = (work.held, [REST; 2]);
            }
            self.out = (self.out + dt * 9.0).min(1.0);
        }
        let previous = self.before.filter(|b| b.cell == work.cell && b.progress <= work.progress);
        if !previous.is_some_and(|b| b.held == work.held && b.blows == work.blows) {
            self.low = self.lifts;
        }
        // A new tool can change the pace mid-block. Count only crossings
        // since the last frame, using the current pace for both endpoints.
        let count = |progress: f32| (progress * work.blows as f32) as u32;
        let met = count(work.progress) - previous.map_or(0, |b| count(b.progress));
        self.met = self.met.wrapping_add(met);
        let way = work.progress * work.blows as f32;
        // From wherever the arm was, a new block never makes it jump.
        let from = |low: f32, high: f32| low + (high - low) * (way / RAISE).min(1.0);
        if work.held == Held::Hands {
            for side in 0..2 {
                // Each hand strikes every other time.
                let turn = (way + ((self.past + side as u32) % 2) as f32) % 2.0;
                self.lifts[side] = from(self.low[side], lift(turn * 0.5));
            }
        } else {
            self.lifts = [from(self.low[0], lift(way % 1.0)); 2];
        }
        self.before = Some(work);
        if self.broke {
            self.past = self.past.wrapping_add(work.blows);
            (self.work, self.before, self.broke) = (None, None, false);
        }
    }
}

/// Where something is held, and how it is turned.
#[derive(Clone, Copy)]
pub struct Pose {
    pub at: V3,
    pub turn: Turn,
}

impl Pose {
    pub fn point(&self, local: V3) -> V3 {
        add(self.at, self.turn.apply(local))
    }
}

/// Length of the handles.
pub const LONG: f32 = 0.72;
/// What meets the block, along the handle (x) and ahead of it (-z).
pub const PICK_TIP: V3 = [LONG - 0.1, 0.0, -0.25];
pub const AXE_TIP: V3 = [LONG - 0.03, 0.0, -0.13];
/// Of an open hand, whose fingers go to -z and whose back is y.
pub const FINGERS: V3 = [0.0, -0.035, -0.158];

fn mix(a: V3, b: V3, t: f32) -> V3 {
    add(scale(a, 1.0 - t), scale(b, t))
}

/// x along the handle, -z to where it strikes.
fn frame(handle: V3, strikes: V3) -> Turn {
    let x = normalize(handle);
    let z = normalize(scale(sub(strikes, scale(x, dot(strikes, x))), -1.0));
    Turn([x, cross(z, x), z])
}

/// -z along the fingers, y out of the back of the hand.
fn palm(fingers: V3, back: V3) -> Turn {
    let z = normalize(scale(fingers, -1.0));
    let x = normalize(cross(back, z));
    Turn([x, cross(z, x), z])
}

/// Everything comes up from below the picture.
pub fn hidden(out: f32) -> V3 {
    let k = (1.0 - out) * (1.0 - out);
    [0.1 * k, -0.75 * k, 0.12 * k]
}

/// The tool at this height of the arms. Its origin is the end of the handle.
pub fn tool(held: Held, lift: f32) -> Pose {
    let (tip, local, met, high, up) = match held {
        Held::Axe => ([0.045, -0.055, -0.98], AXE_TIP, [[-0.45, 0.78, -0.42], [-0.8, -0.15, -0.75]], [[0.1, 0.97, 0.12], [-0.6, 0.1, -0.8]], [0.36, -0.62, -0.74]),
        _ => ([0.032, -0.045, -0.98], PICK_TIP, [[-0.28, 0.86, -0.42], [-0.4, -0.3, -0.95]], [[0.12, 0.98, 0.12], [-0.25, 0.1, -1.0]], [0.33, -0.63, -0.72]),
    };
    let low = sub(tip, frame(met[0], met[1]).apply(local));
    Pose { at: mix(low, up, lift), turn: frame(mix(met[0], high[0], lift), mix(met[1], high[1], lift)) }
}

/// An open hand, `side` is 1 for the right one. Its origin is the wrist.
pub fn hand(side: f32, lift: f32) -> Pose {
    let met = [[-0.25 * side, 0.6, -0.76], [0.2 * side, 0.9, 0.5]];
    let high = [[-0.15 * side, 0.85, -0.55], [0.3 * side, 0.55, 0.85]];
    let low = sub([0.03 * side, -0.05, -0.78], palm(met[0], met[1]).apply(FINGERS));
    let up = [0.2 * side, -0.33, -0.47];
    Pose { at: mix(low, up, lift), turn: palm(mix(met[0], high[0], lift), mix(met[1], high[1], lift)) }
}

/// How near to the eye everything has to be drawn so that none of it is in a
/// wall. Nearer and smaller in the same measure, it looks the same.
pub fn nearness(points: &[V3], free: impl Fn(V3) -> bool) -> f32 {
    let mut k = 1.0;
    while k > 0.26 && !points.iter().all(|p| free(scale(*p, k))) {
        k -= 0.04;
    }
    k
}
