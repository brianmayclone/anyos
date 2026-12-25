//! Fish: shoals that keep together, avoid the banks, flee from people and
//! come to look at a bait. Rules only.

use alloc::vec::Vec;

use crate::block;
use crate::math::*;
use crate::world::World;

/// Fish around one player, and how far away they are forgotten.
const MOST: usize = 18;
const FAR: f32 = 46.0;
/// How far a bait is seen.
const SIGHT: f32 = 9.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Kind {
    Trout = 0,
    Perch = 1,
    /// Large and strong.
    Pike = 2,
}

impl Kind {
    pub fn from_u8(n: u8) -> Option<Self> {
        [Self::Trout, Self::Perch, Self::Pike].get(n as usize).copied()
    }
    pub fn name(self) -> &'static str {
        ["Trout", "Perch", "Pike"][self as usize]
    }
    /// Lightest and heaviest, in kilograms.
    fn weights(self) -> (f32, f32) {
        [(0.4, 2.2), (0.2, 1.1), (1.8, 8.0)][self as usize]
    }
}

#[derive(Clone, Debug)]
pub struct Fish {
    pub id: u32,
    pub kind: Kind,
    pub weight: f32,
    pub pos: V3,
    pub vel: V3,
    /// Where the head looks.
    pub ahead: V3,
    /// Drives the tail.
    pub beat: f32,
    /// On a hook, `Angling` moves it.
    pub hooked: bool,
    /// Seconds without interest in a bait.
    pub wary: f32,
    aim: V3,
    until: f32,
}

impl Fish {
    pub fn new(id: u32, kind: Kind, weight: f32, pos: V3) -> Self {
        let ahead = [0.0, 0.0, -1.0];
        Self { id, kind, weight, pos, vel: [0.0; 3], ahead, beat: 0.0, hooked: false, wary: 0.0, aim: ahead, until: 0.0 }
    }

    /// From mouth to tail, in blocks.
    pub fn long(&self) -> f32 {
        let slim = if self.kind == Kind::Pike { 0.68 } else { 0.54 };
        slim * root(self.weight.max(0.05))
    }

    /// Turn to where it swims and move the tail.
    pub fn pose(&mut self, dt: f32) {
        let speed = length(self.vel);
        if speed > 0.05 {
            let way = scale(self.vel, 1.0 / speed);
            let mixed = add(self.ahead, scale(sub(way, self.ahead), (dt * 7.0).min(1.0)));
            if length(mixed) > 0.05 {
                self.ahead = normalize(mixed);
            }
        }
        self.beat += dt * (2.5 + speed * 7.0);
        self.beat -= if self.beat > 628.3 { 628.3 } else { 0.0 };
    }
}

/// Cube roots without a library.
fn root(x: f32) -> f32 {
    let mut y = 1.0f32;
    for _ in 0..12 {
        y -= (y * y * y - x) / (3.0 * y * y);
    }
    y
}

/// Water at a place, with some more above so that no back looks out.
pub fn wet(world: &World, p: V3) -> bool {
    let is = |p: V3| {
        let [x, y, z] = cell(p);
        world.get_block(x, y, z) == block::WATER
    };
    is(p) && is(add(p, [0.0, 0.28, 0.0]))
}

pub struct Shoal {
    pub fish: Vec<Fish>,
    random: Random,
    next: u32,
    until: f32,
}

impl Shoal {
    pub fn new(seed: u32) -> Self {
        Self { fish: Vec::new(), random: Random(seed ^ 0xF15C), next: 1, until: 0.5 }
    }

    pub fn add(&mut self, kind: Kind, weight: f32, pos: V3) -> u32 {
        let id = self.next;
        self.next += 1;
        self.fish.push(Fish::new(id, kind, weight, pos));
        id
    }

    pub fn get(&mut self, id: u32) -> Option<&mut Fish> {
        self.fish.iter_mut().find(|f| f.id == id)
    }

    /// The nearest one that would look at a bait here.
    pub fn curious(&self, bait: V3) -> Option<u32> {
        let far = |f: &&Fish| length(sub(f.pos, bait));
        let willing = self.fish.iter().filter(|f| !f.hooked && f.wary <= 0.0);
        willing.filter(|f| far(f) < SIGHT).min_by(|a, b| far(a).total_cmp(&far(b))).map(|f| f.id)
    }

    /// `baits` are the places of hooks and the fish that comes to each.
    pub fn step(&mut self, world: &World, people: &[V3], baits: &[(V3, u32)], dt: f32) {
        self.until -= dt;
        if self.until <= 0.0 {
            self.until = 0.8;
            self.fish.retain(|f| f.hooked || people.iter().any(|p| length(sub(*p, f.pos)) < FAR));
            for p in people {
                self.settle(world, *p);
            }
        }
        let all: Vec<(u32, Kind, V3, V3)> = self.fish.iter().map(|f| (f.id, f.kind, f.pos, f.vel)).collect();
        for f in &mut self.fish {
            f.wary -= dt;
            if f.hooked {
                f.pose(dt);
                continue;
            }
            f.until -= dt;
            if f.until <= 0.0 {
                f.until = 1.5 + self.random.unit() * 4.0;
                f.aim = normalize([self.random.around(1.0), self.random.around(0.18), self.random.around(1.0) + 0.001]);
            }
            let calm = if f.kind == Kind::Pike { 0.45 } else { 0.7 };
            let mut want = scale(f.aim, calm);
            if f.kind != Kind::Pike {
                for &(id, kind, pos, vel) in &all {
                    let way = sub(pos, f.pos);
                    let far = length(way);
                    if id == f.id || kind != f.kind || far > 3.2 || far < 0.001 {
                        continue;
                    }
                    // Together, the same way, but not on top of each other.
                    want = add(want, scale(vel, 0.22));
                    want = add(want, scale(way, if far < 0.5 { -0.9 / far } else { 0.1 }));
                }
            }
            if let Some((bait, _)) = baits.iter().find(|b| b.1 == f.id) {
                let way = sub(*bait, f.pos);
                let far = length(way);
                want = scale(way, if far > 0.05 { (far * 1.6).min(1.5) / far } else { 0.0 });
            }
            let scared = people.iter().map(|p| sub(f.pos, add(*p, [0.0, 0.8, 0.0]))).find(|w| length(*w) < 2.6);
            if let Some(way) = scared {
                want = scale(normalize([way[0], way[1] * 0.2, way[2] + 0.001]), 3.6);
                f.wary = f.wary.max(4.0);
            }
            let most = if scared.is_some() { 3.6 } else { 1.5 };
            let speed = length(want);
            if speed > most {
                want = scale(want, most / speed);
            }
            if let Some(way) = open(world, f.pos, want, 0.5 + f.long()) {
                if way != want && speed > 0.0 {
                    f.aim = normalize(way);
                }
                want = way;
            }
            f.vel = add(f.vel, scale(sub(want, f.vel), (dt * 3.5).min(1.0)));
            swim(world, f, dt);
            f.pose(dt);
        }
    }

    /// New fish in deep water, out of the way of a player.
    fn settle(&mut self, world: &World, near: V3) {
        let around = self.fish.iter().filter(|f| length(sub(f.pos, near)) < FAR).count();
        if around >= MOST {
            return;
        }
        for _ in 0..14 {
            let (s, c) = sin_cos(self.random.unit() * core::f32::consts::TAU);
            let far = 7.0 + self.random.unit() * 24.0;
            let [x, _, z] = cell([near[0] + s * far, 0.0, near[2] + c * far]);
            let y = near[1] as i32 - 1 - (self.random.unit() * 7.0) as i32;
            let water = |x, y, z| world.get_block(x, y, z) == block::WATER;
            // No fish in wells and puddles.
            let wide = [(3, 0), (-3, 0), (0, 3), (0, -3)].iter().all(|d| water(x + d.0, y, z + d.1));
            if !(wide && water(x, y, z) && water(x, y + 1, z)) {
                continue;
            }
            let kind = match self.random.unit() {
                n if n < 0.45 => Kind::Trout,
                n if n < 0.88 => Kind::Perch,
                _ => Kind::Pike,
            };
            let count = if kind == Kind::Pike { 1 } else { 3 + (self.random.unit() * 4.0) as usize };
            let (light, heavy) = kind.weights();
            let aim = normalize([self.random.around(1.0), 0.0, self.random.around(1.0) + 0.001]);
            for _ in 0..count.min(MOST - around) {
                let n = self.random.unit();
                let pos = add([x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5], self.random.vector(0.8));
                if wet(world, pos) {
                    let id = self.add(kind, light + (heavy - light) * n * n, pos);
                    if let Some(f) = self.get(id) {
                        (f.aim, f.ahead, f.until) = (aim, aim, 3.0);
                    }
                }
            }
            return;
        }
    }
}

/// The way somebody wants to swim, turned until there is water.
fn open(world: &World, from: V3, want: V3, far: f32) -> Option<V3> {
    let speed = length(want);
    if speed < 0.01 {
        return Some(want);
    }
    let free = |way: V3| wet(world, add(from, scale(way, far / speed)));
    if free(want) {
        return Some(want);
    }
    [0.6f32, -0.6, 1.2, -1.2, 1.9, -1.9, 2.6, -2.6, 3.14].into_iter().find_map(|angle| {
        let (s, c) = sin_cos(angle);
        let way = [want[0] * c - want[2] * s, 0.0, want[0] * s + want[2] * c];
        free(way).then_some(way)
    })
}

/// Move as far as the water reaches. False at its end.
pub fn swim(world: &World, f: &mut Fish, dt: f32) -> bool {
    let to = add(f.pos, scale(f.vel, dt));
    if wet(world, to) {
        f.pos = to;
        return true;
    }
    for level in [[to[0], f.pos[1], f.pos[2]], [f.pos[0], f.pos[1], to[2]], [f.pos[0], f.pos[1] - dt, f.pos[2]]] {
        if wet(world, level) {
            f.pos = level;
            break;
        }
    }
    f.vel = scale(f.vel, 0.5);
    false
}

/// How many pieces a fish gives.
pub fn portions(weight: f32) -> usize {
    1 + (weight > 1.8) as usize + (weight > 4.5) as usize
}
