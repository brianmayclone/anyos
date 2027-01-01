//! Everything that moves without a will: falling buildings and trees, loose
//! blocks, things to pick up and chips.

use alloc::vec::Vec;

use super::flow::Flow;
use super::structure::Group;
use super::heap::{self, Heaps};
use super::{step, structure, Cell, SIDES};
use crate::relief;
use crate::block;
use crate::math::*;
use crate::world::World;

const GRAVITY: f32 = 24.0;
/// Loose blocks tumbling at once. The rest of a large ruin drops in place.
const LOOSE: usize = 320;
/// Layers that break when a large body lands. The rest falls on.
const CRUSHED: i32 = 3;
/// Speed at which a grain leaves the edge of a heap.
const SLIP: f32 = 1.8;
const CHIPS: usize = 600;
/// How deep things press into grown ground before it holds them.
const SINK: f32 = 0.3;
const ITEMS: usize = 256;
/// Seconds until a thing nobody picks up is gone.
const ITEM_LIFE: f32 = 300.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// A block that comes to rest in the world again.
    Loose,
    /// A thing to pick up.
    Item,
    /// Dust and splinters, only to look at.
    Chip,
}

/// Slower things on the ground do not roll any more, and how fast they tip
/// over onto a side.
const CALM: f32 = 0.6;
const TIPS: f32 = 9.0;

/// A single cube.
#[derive(Clone)]
pub struct Cube {
    pub key: u32,
    pub kind: Kind,
    pub id: block::Id,
    pub pos: V3,
    pub vel: V3,
    pub turn: Turn,
    pub spin: V3,
    /// Half of the edge.
    pub half: f32,
    pub age: f32,
    resting: f32,
    /// How often it slipped off an edge.
    slips: u8,
}

/// Blocks that still hold together while they fall.
pub struct Body {
    pub parts: Group,
    /// Number for the renderer, which keeps a mesh per body.
    pub id: u32,
    /// Turns around this point, in the place where the body broke off.
    pub pivot: V3,
    pub moved: V3,
    pub turn: Turn,
    /// A tree tips over to this side, other bodies drop straight.
    pub tips: Option<V3>,
    speed: f32,
    age: f32,
    /// Somebody steers it instead of letting it fall.
    pub craft: Option<super::craft::Craft>,
}

/// What others may want to know about: sound, damage, dust.
#[derive(Clone, Copy, Debug)]
pub struct Impact {
    pub pos: V3,
    pub speed: f32,
}

pub struct Bodies {
    pub cubes: Vec<Cube>,
    pub bodies: Vec<Body>,
    /// Ships that lie at anchor.
    pub moored: super::mooring::Moorings,
    pub impacts: Vec<Impact>,
    pub random: Random,
    /// Dust of this step for guests: material, place and amount.
    pub bursts: Vec<(block::Id, V3, usize)>,
    /// The same for the ears of the player.
    pub heard: Vec<(block::Id, V3, usize)>,
    /// Water that breaks up, for the picture: place, amount and force.
    pub sprays: Vec<(V3, usize, f32)>,
    /// What has just gone to pieces, where, and how many: dust rises there.
    pub clouds: Vec<(block::Id, V3, usize)>,
    heaps: Heaps,
    next: u32,
}

impl Bodies {
    pub fn new(seed: u32) -> Self {
        Self { cubes: Vec::new(), bodies: Vec::new(), moored: Default::default(), impacts: Vec::new(), random: Random(seed), bursts: Vec::new(), heard: Vec::new(), sprays: Vec::new(), clouds: Vec::new(), heaps: Heaps::default(), next: 1 }
    }

    /// A number for a new body.
    pub fn number(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    fn count(&self, kind: Kind) -> usize {
        self.cubes.iter().filter(|c| c.kind == kind).count()
    }

    fn cube(&mut self, kind: Kind, id: block::Id, pos: V3, vel: V3, half: f32) {
        let spin = self.random.vector(if kind == Kind::Loose { 4.0 } else { 7.0 });
        self.next += 1;
        self.cubes.push(Cube { key: self.next, kind, id, pos, vel, turn: Turn::NONE, spin, half, age: 0.0, resting: 0.0, slips: 0 });
    }

    /// Hurl a loose block away.
    pub fn throw(&mut self, id: block::Id, pos: V3, vel: V3) {
        if self.count(Kind::Loose) < LOOSE {
            self.cube(Kind::Loose, id, pos, vel, 0.48);
        }
    }

    /// Let a thing jump out of a broken block.
    /// Somebody throws a thing away.
    pub fn toss(&mut self, id: block::Id, from: V3, look: V3) {
        self.drop_item(id, add(from, scale(look, 0.4)));
        if let Some(thing) = self.cubes.last_mut().filter(|c| c.kind == Kind::Item && c.age == 0.0) {
            thing.vel = add(scale(look, 7.5), [0.0, 1.6, 0.0]);
        }
    }

    pub fn drop_item(&mut self, id: block::Id, pos: V3) {
        let whole = block::yields(id);
        let id = block::item(id);
        if !whole || !block::is_collectible(id) {
            return;
        }
        if self.count(Kind::Item) >= ITEMS {
            if let Some(oldest) = self.cubes.iter().position(|c| c.kind == Kind::Item) {
                self.cubes.remove(oldest);
            }
        }
        let vel = [self.random.around(1.3), 3.2 + self.random.unit(), self.random.around(1.3)];
        self.cube(Kind::Item, id, pos, vel, 0.14);
    }

    pub fn chips(&mut self, id: block::Id, pos: V3, amount: usize, force: f32) {
        if self.heard.len() < 16 {
            self.heard.push((id, pos, amount));
        }
        if self.bursts.len() < 64 {
            self.bursts.push((id, pos, amount));
        }
        // Water has no pieces.
        if id == block::WATER {
            if self.sprays.len() < 16 {
                self.sprays.push((pos, amount, force));
            }
            return;
        }
        if self.clouds.len() < 16 {
            self.clouds.push((id, pos, amount));
        }
        let room = CHIPS.saturating_sub(self.count(Kind::Chip));
        for _ in 0..amount.min(room) {
            let from = add(pos, self.random.vector(0.4));
            let mut vel = self.random.vector(force);
            vel[1] = vel[1].abs() + force * 0.3;
            let half = 0.03 + self.random.unit() * 0.045;
            self.cube(Kind::Chip, id, from, vel, half);
        }
    }

    /// Only the dust, for a guest that does not decide about blocks.
    pub fn step_chips(&mut self, world: &World, dt: f32) {
        self.cubes.retain_mut(|c| {
            c.kind != Kind::Chip || {
                c.fly(world, dt);
                c.age <= 0.9 + c.half * 9.0
            }
        });
    }

    /// Check what the empty or new cells in `starts` leave without hold, take
    /// it out of the world and let it fall. Trees fall towards `away`.
    pub fn collapse(&mut self, world: &mut World, flow: &mut Flow, starts: &[Cell], away: V3) {
        starts.iter().for_each(|&c| self.heaps.stir(c));
        for parts in structure::falling(world, starts) {
            for &([x, y, z], _) in &parts {
                world.set_block(x, y, z, block::AIR);
                flow.wake([x, y, z]);
            }
            let logs = parts.iter().filter(|(_, id)| *id == block::WOOD_LOG).count();
            let tree = logs >= 2 && parts.iter().any(|(_, id)| block::is_leaves(*id));
            let low = parts.iter().map(|(c, _)| c[1]).filter(|_| true).min().unwrap_or(0);
            let base = parts
                .iter()
                .filter(|(c, id)| if tree { *id == block::WOOD_LOG } else { c[1] == low })
                .min_by_key(|(c, _)| c[1])
                .map_or([0; 3], |(c, _)| *c);
            let mut pivot = [base[0] as f32 + 0.5, base[1] as f32, base[2] as f32 + 0.5];
            let away = normalize([away[0] + 0.001, 0.0, away[2]]);
            if tree {
                pivot = add(pivot, scale(away, 0.4));
            }
            self.next += 1;
            self.bodies.push(Body {
                parts,
                id: self.next,
                pivot,
                moved: [0.0; 3],
                turn: Turn::NONE,
                tips: tree.then_some(away),
                speed: if tree { 0.35 } else { 0.0 },
                age: 0.0,
                craft: None,
            });
        }
    }

    /// Rock of the land comes down, block by block.
    pub fn cave_in(&mut self, world: &mut World, flow: &mut Flow, cells: &[Cell]) {
        for &[x, y, z] in cells {
            let id = world.get_block(x, y, z);
            world.set_block(x, y, z, block::AIR);
            flow.wake([x, y, z]);
            self.next += 1;
            let pivot = [x as f32 + 0.5, y as f32, z as f32 + 0.5];
            // Not all at once.
            let speed = self.random.unit() * 1.2;
            self.bodies.push(Body { parts: alloc::vec![([x, y, z], id)], id: self.next, pivot, moved: [0.0; 3], turn: Turn::NONE, tips: None, speed, age: 0.0, craft: None });
        }
    }

    pub fn step(&mut self, world: &mut World, flow: &mut Flow, dt: f32) {
        self.step_around(world, flow, dt, |_| false);
    }

    /// Falling blocks can hit people, but must not turn solid around them.
    pub fn step_around(&mut self, world: &mut World, flow: &mut Flow, dt: f32, stands: impl Fn(Cell) -> bool) {
        self.crumble(world, flow);
        let mut i = 0;
        while i < self.bodies.len() {
            if self.bodies[i].craft.is_none() && self.bodies[i].fall(world, dt) {
                let body = self.bodies.swap_remove(i);
                self.land(world, flow, body, &stands);
            } else {
                i += 1;
            }
        }
        // Dropping an item can evict an older one and shift the cubes below.
        let mut drops = Vec::new();
        let mut i = 0;
        while i < self.cubes.len() {
            let mut cube = self.cubes[i].clone();
            let hit = cube.fly(world, dt);
            if hit > 4.0 && cube.kind == Kind::Loose {
                self.impacts.push(Impact { pos: cube.pos, speed: hit });
                self.chips(cube.id, cube.pos, 3, 2.0);
            }
            // Sand that came to rest on the edge of a heap slips on.
            let slips = cube.kind == Kind::Loose && cube.resting > 0.08 && cube.slip(world);
            let over = match cube.kind {
                Kind::Chip => cube.age > 0.9 + (cube.half * 9.0),
                Kind::Item => cube.age > ITEM_LIFE || cube.pos[1] < -8.0,
                Kind::Loose if slips => false,
                Kind::Loose if cube.resting > 0.25 || cube.age > 20.0 => {
                    if let Err(place) = self.rest(world, flow, cell(cube.pos), cube.id, true, &stands) {
                        drops.push((cube.id, place));
                    }
                    true
                }
                Kind::Loose => cube.pos[1] < -8.0,
            };
            self.cubes[i] = cube;
            if over {
                self.cubes.swap_remove(i);
            } else {
                i += 1;
            }
        }
        for (id, place) in drops {
            self.drop_item(id, super::centre(place));
        }
    }

    /// Grains on the steep sides of heaps let go.
    fn crumble(&mut self, world: &mut World, flow: &mut Flow) {
        let room = LOOSE.saturating_sub(self.count(Kind::Loose));
        for (c, id, side) in self.heaps.slipping(world, room) {
            world.set_block(c[0], c[1], c[2], block::AIR);
            flow.wake(c);
            self.heaps.stir(c);
            let aside = side.map(|v| v as f32);
            self.cube(Kind::Loose, id, super::centre(c), add(scale(aside, SLIP), [0.0, 1.2, 0.0]), 0.48);
            self.chips(id, add(super::centre(c), scale(aside, 0.5)), 2, 1.0);
        }
    }

    /// A block becomes part of the world again. Return the cell for a
    /// pickup if somebody stands where the block would come to rest.
    fn rest(&mut self, world: &mut World, flow: &mut Flow, at: Cell, id: block::Id, slide: bool, stands: &impl Fn(Cell) -> bool) -> Result<(), Cell> {
        let Some(place @ [x, y, z]) = landing(world, at, id, slide) else { return Ok(()) };
        // Check the final cell: a grain may have slid into another column.
        if stands(place) {
            return Err(place);
        }
        world.set_block(x, y, z, id);
        flow.wake([x, y + 1, z]);
        if heap::slides(id) {
            self.heaps.stir(place);
        }
        Ok(())
    }

    /// A body reached the ground. Short falls leave it whole.
    fn land(&mut self, world: &mut World, flow: &mut Flow, mut body: Body, stands: &impl Fn(Cell) -> bool) {
        let speed = if body.tips.is_some() { 9.0 } else { body.speed };
        let whole = body.tips.is_none() && (speed < 7.0 && body.parts.len() < 12 || body.parts.iter().all(|(_, id)| structure::granular(*id)));
        let low = body.parts.iter().map(|(c, _)| c[1]).min().unwrap_or(0);
        if !whole && body.tips.is_none() {
            let above: Group = body.parts.iter().filter(|(c, _)| c[1] >= low + CRUSHED).copied().collect();
            if !above.is_empty() {
                body.parts.retain(|(c, _)| c[1] < low + CRUSHED);
                self.next += 1;
                let (pivot, moved) = (body.pivot, body.moved);
                self.bodies.push(Body { parts: above, id: self.next, pivot, moved, turn: Turn::NONE, tips: None, speed: speed * 0.7, age: 0.0, craft: None });
            }
        }
        let mut heavy = LOOSE.saturating_sub(self.count(Kind::Loose));
        let mut parts: Vec<(V3, block::Id)> = body.parts.iter().map(|&(c, id)| (body.place(c), id)).collect();
        parts.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]));
        self.impacts.push(Impact { pos: add(body.pivot, body.moved), speed });
        for (n, (pos, id)) in parts.into_iter().enumerate() {
            if block::is_leaves(id) && body.tips.is_some() {
                self.chips(id, pos, 3, 2.5);
            } else if id == block::WOOD_LOG && body.tips.is_some() {
                self.drop_item(id, pos);
                self.chips(id, pos, 2, 2.0);
            } else if block::is_slim(id) {
                self.drop_item(id, pos);
            } else if !whole && block::is_glass(id) {
                self.chips(id, pos, 6, 4.0);
            } else if !whole && heavy > 0 {
                heavy -= 1;
                let push = self.random.vector(2.6);
                let vel = [push[0], -speed * 0.25 + push[1].abs(), push[2]];
                self.cube(Kind::Loose, id, pos, vel, 0.48);
                if n % 4 == 0 {
                    self.chips(id, pos, 3, 3.0);
                }
            } else if let Err(place) = self.rest(world, flow, cell(pos), id, !whole, stands) {
                self.drop_item(id, super::centre(place));
            }
        }
    }

    /// Whether blocks are on their way down.
    pub fn moving(&self) -> bool {
        self.bodies.iter().any(|b| b.craft.is_none()) || self.cubes.iter().any(|c| c.kind == Kind::Loose)
    }

    /// Things to pick up that have come to rest.
    pub fn lying(&self) -> impl Iterator<Item = (block::Id, V3)> + '_ {
        self.cubes.iter().filter(|c| c.kind == Kind::Item && c.age > 0.5 && length(c.vel) < 1.5).map(|c| (c.id, c.pos))
    }

    /// Draw things near a player towards them. `take` says whether there is
    /// room for one, and then has it.
    pub fn collect(&mut self, at: V3, dt: f32, mut take: impl FnMut(block::Id) -> bool) {
        let middle = add(at, [0.0, 0.7, 0.0]);
        self.cubes.retain_mut(|c| {
            if c.kind != Kind::Item || c.age < 0.5 {
                return true;
            }
            let way = sub(middle, c.pos);
            let far = length(way);
            if far < 0.7 {
                return !take(c.id);
            }
            if far < 2.2 {
                c.vel = add(c.vel, scale(way, 60.0 * dt / far));
            }
            true
        });
    }
}

impl Body {
    /// One that only follows what a server tells.
    pub fn shown(id: u32, pivot: V3, tips: Option<V3>, parts: Group) -> Self {
        Self { parts, id, pivot, moved: [0.0; 3], turn: Turn::NONE, tips, speed: 0.0, age: 0.0, craft: None }
    }

    /// Present place of the middle of a block.
    pub fn place(&self, c: Cell) -> V3 {
        self.point([c[0] as f32 + 0.5, c[1] as f32 + 0.5, c[2] as f32 + 0.5])
    }

    /// Present place of a point given where the body broke off.
    pub fn point(&self, p: V3) -> V3 {
        add(add(self.pivot, self.moved), self.turn.apply(sub(p, self.pivot)))
    }

    /// Move on. True when the body hits something.
    fn fall(&mut self, world: &World, dt: f32) -> bool {
        self.age += dt;
        if let Some(away) = self.tips {
            // An upright pole: the further it leans the faster it falls.
            let height = self.parts.iter().map(|(c, _)| c[1] as f32 - self.pivot[1]).fold(2.0, f32::max);
            let up = self.turn.0[1];
            let lean = sqrt(1.0 - up[1] * up[1]).max(0.05);
            self.speed += 1.5 * GRAVITY / (height + 1.0) * lean * dt;
            self.turn.spin(scale(cross([0.0, 1.0, 0.0], away), self.speed * dt));
            if !self.supported(world) {
                self.moved[1] -= 4.0 * dt;
            }
            let hit = self.age > 0.25
                && self.parts.iter().any(|&(c, id)| {
                    id == block::WOOD_LOG && c[1] as f32 > self.pivot[1] + 0.9 && solid(world, self.place(c))
                });
            return hit || up[1] < -0.2 || self.age > 8.0;
        }
        self.speed = (self.speed + GRAVITY * dt).min(40.0);
        let next = self.moved[1] - self.speed * dt;
        // The parts keep to their columns, so whole cells decide.
        for cells in floor(-self.moved[1])..=floor(-next) {
            let blocked = self.parts.iter().any(|&([x, y, z], _)| {
                y - cells - 1 < 0 || world.is_solid(x, y - cells - 1, z)
            });
            if blocked {
                self.moved[1] = -(cells as f32);
                return true;
            }
        }
        self.moved[1] = next;
        false
    }

    fn supported(&self, world: &World) -> bool {
        let foot = add(self.pivot, self.moved);
        solid(world, sub(foot, [0.0, 0.2, 0.0])) || solid(world, sub(foot, add(scale(self.tips.unwrap_or([0.0; 3]), 0.7), [0.0, 0.2, 0.0])))
    }
}

fn solid(world: &World, p: V3) -> bool {
    let [x, y, z] = cell(p);
    world.is_solid(x, y, z)
}

/// A free cell for something that came down here, on top of what is there.
/// Nothing climbs a wall: below one it crushes what is slim, or lies beside.
fn raised(world: &World, [x, y, z]: Cell) -> Cell {
    let free = |[x, y, z]: Cell| world.can_place(x, y, z);
    let up = (0..12).find(|up| free([x, y + up, z])).unwrap_or(0);
    if up <= 3 {
        return [x, y + up, z];
    }
    if block::is_slim(world.get_block(x, y, z)) {
        return [x, y, z];
    }
    let beside = SIDES[2..].iter().map(|side| step([x, y, z], *side)).find(|c| free(*c));
    beside.unwrap_or([x, y + up, z])
}

/// Where a falling block comes to rest, on top of what is there.
fn landing(world: &World, at: Cell, id: block::Id, slide: bool) -> Option<Cell> {
    // On soft ground the middle of a block is still within the cell below it.
    let [mut x, mut y, mut z] = raised(world, [at[0], at[1].max(1), at[2]]);
    // Down, and over the edge of a heap that is steeper than a stair.
    for turn in 0..64 {
        if y > 1 && world.can_place(x, y - 1, z) {
            y -= 1;
            continue;
        }
        if !slide {
            break;
        }
        let Some(side) = heap::way(world, [x, y, z], id, turn) else { break };
        (x, z) = (x + side[0], z + side[2]);
    }
    for y in y..y + 12 {
        if world.can_place(x, y, z) || block::is_slim(world.get_block(x, y, z)) {
            return Some([x, y, z]);
        }
    }
    None
}

impl Cube {
    /// One that only follows what a server tells.
    pub fn shown(key: u32, kind: Kind, id: block::Id, pos: V3) -> Self {
        let half = if kind == Kind::Item { 0.14 } else { 0.48 };
        Self { key, kind, id, pos, vel: [0.0; 3], turn: Turn::NONE, spin: [0.0; 3], half, age: 1.0, resting: 0.0, slips: 0 }
    }

    /// A loose block that somebody can pick up from now on.
    pub fn become_item(&mut self) {
        if self.kind == Kind::Loose && block::is_collectible(block::item(self.id)) {
            (self.kind, self.id, self.half, self.age) = (Kind::Item, block::item(self.id), 0.14, 0.0);
        }
    }

    fn touches(&self, world: &World, pos: V3) -> bool {
        // Loose blocks are a bit slimmer to the world, so they fit into gaps.
        let r = self.half * 0.94;
        let low = cell(sub(pos, [r; 3]));
        let high = cell(add(pos, [r; 3]));
        // Grown ground does not catch the edges, the middle rests on it.
        let skin = |x, y, z| match relief::slope(world, [x, y, z]) {
            Some(s) => y <= s.cell && y as f32 >= s.lowest() - 2.0,
            None => y as f32 + 1.0 < pos[1] - r + SINK && relief::floor_of(world, [x, y, z]) == Some(y),
        };
        (low[1]..=high[1]).any(|y| {
            (low[2]..=high[2]).any(|z| (low[0]..=high[0]).any(|x| relief::blocks(world, x, y, z) && !skin(x, y, z)))
        }) || relief::depth(world, sub(pos, [0.0, r, 0.0])).is_some_and(|deep| deep > SINK)
    }

    /// Rest and roll on grown ground. Returns the speed towards it if the cube
    /// is on it.
    fn roll(&mut self, world: &World, dt: f32) -> Option<f32> {
        let foot = sub(self.pos, [0.0, self.half * 0.94, 0.0]);
        let [x, y, z] = cell(foot);
        let (deep, n) = match relief::depth(world, foot) {
            Some(deep) => (deep, relief::normal(world, foot)?),
            None if relief::floor_of(world, [x, y, z]) == Some(y) => (y as f32 + 1.0 - foot[1], [0.0, 1.0, 0.0]),
            None => return None,
        };
        let towards = -dot(self.vel, n);
        // Only just above the ground it still follows it down.
        if !(-0.06..=SINK * 1.5).contains(&deep) || towards < -0.5 {
            return None;
        }
        self.pos[1] += deep;
        let bounce = if towards < 1.5 { 1.0 } else { 1.28 };
        self.vel = add(self.vel, scale(n, towards * bounce));
        // Loose earth grips the ground, a stone rolls once it is steep enough.
        // Once it moves, it takes a while to stop on a level place.
        let (grip, brake) = if structure::granular(self.id) || self.kind == Kind::Item { (0.62, 0.8) } else { (0.27, 0.14) };
        let rolls = sqrt(n[0] * n[0] + n[2] * n[2]) > grip * n[1];
        // What gravity adds along the ground in a step. Turning takes up a
        // third of it, a grip all of it and speed besides.
        let pull = scale([n[0] * n[1], n[1] * n[1] - 1.0, n[2] * n[1]], GRAVITY * dt);
        self.vel = sub(self.vel, scale(pull, if rolls { 0.33 } else { 1.0 }));
        if !rolls {
            let speed = length(self.vel);
            self.vel = scale(self.vel, 1.0 - (GRAVITY * brake * dt / speed.max(0.001)).min(1.0));
        }
        Some(towards)
    }

    /// Off the edge of a heap that is too steep here.
    fn slip(&mut self, world: &World) -> bool {
        if !heap::slides(self.id) || self.slips >= 3 {
            return false;
        }
        let [x, y, z] = cell(self.pos);
        let from = raised(world, [x, y, z]);
        let Some(side) = heap::way(world, from, self.id, self.key as usize) else { return false };
        self.vel = [side[0] as f32 * SLIP, 1.6, side[2] as f32 * SLIP];
        self.resting = 0.0;
        self.slips += 1;
        true
    }

    /// Move on by a step. Returns the speed of a hit.
    fn fly(&mut self, world: &World, dt: f32) -> f32 {
        self.age += dt;
        let [x, y, z] = cell(self.pos);
        let wet = world.water_top(x, y, z).is_some_and(|top| self.pos[1] < top);
        let floats = matches!(self.id, block::WOOD_LOG | block::WOOD_PLANKS | block::WORKBENCH | block::HELM | block::WHEEL | block::LEAVES | block::NEEDLES) || self.kind == Kind::Item;
        self.vel[1] -= GRAVITY * dt;
        if wet {
            // Wood and small things rise to the surface, stones sink slowly.
            self.vel[1] += GRAVITY * dt * if floats { 1.25 } else { 0.7 };
            self.vel = scale(self.vel, 1.0 - 2.5 * dt);
        }
        let before = self.pos;
        let stuck = self.touches(world, self.pos);
        let mut hit = 0.0f32;
        let mut grounded = false;
        for axis in [1, 0, 2] {
            let mut next = self.pos;
            next[axis] += self.vel[axis] * dt;
            // Pushed out of a block that came to lie here.
            // Blocks stay where there is land to come to rest on.
            let [x, _, z] = cell(next);
            let lost = self.kind == Kind::Loose && !world.known(x, z);
            if !lost && (stuck || !self.touches(world, next)) {
                self.pos = next;
                continue;
            }
            hit = hit.max(self.vel[axis].abs());
            grounded |= axis == 1 && self.vel[1] < 0.0;
            let bounce = if self.vel[axis].abs() < 1.5 { 0.0 } else { 0.28 };
            self.vel[axis] *= -bounce;
        }
        if stuck {
            self.vel[1] = 4.0;
        }
        let land = if self.kind == Kind::Chip { None } else { self.roll(world, dt) };
        let on_land = land.is_some();
        if let Some(towards) = land {
            hit = hit.max(towards);
            grounded = true;
        }
        if grounded {
            let rub = 1.0 - if on_land { 0.7 } else { 5.0 } * dt;
            self.vel[0] *= rub;
            self.vel[2] *= rub;
            // Roll with the ground instead of sliding over it.
            let r = 1.0 / self.half.max(0.1);
            self.spin = [self.vel[2] * r, self.spin[1] * rub, -self.vel[0] * r];
            if self.kind == Kind::Loose && !on_land {
                self.balance(world, dt);
            }
            if length(self.vel) < CALM {
                self.spin = [0.0; 3];
                let slope = if on_land { relief::normal(world, self.pos) } else { None };
                self.lie(slope.unwrap_or([0.0, 1.0, 0.0]), dt);
            }
        }
        // Also at a trunk that it leans against.
        let way = sub(self.pos, before);
        let slow = dot(self.vel, self.vel) < 0.3 || dot(way, way) < 0.02 * dt * dt;
        self.resting = if (grounded || wet) && slow { self.resting + dt } else { 0.0 };
        self.turn.spin(scale(self.spin, dt));
        hit
    }

    /// Tip over onto the side that is nearest to the ground.
    fn lie(&mut self, up: V3, dt: f32) {
        let sides = if self.kind == Kind::Item && block::is_thing(self.id) { &self.turn.0[1..2] } else { &self.turn.0[..] };
        let Some(axis) = sides.iter().max_by(|a, b| dot(**a, up).abs().total_cmp(&dot(**b, up).abs())) else { return };
        let axis = scale(*axis, if dot(*axis, up) < 0.0 { -1.0 } else { 1.0 });
        self.turn.spin(scale(cross(axis, up), (TIPS * dt).min(1.0)));
    }

    /// A block on an edge slips over it, others come to lie in their cell.
    fn balance(&mut self, world: &World, dt: f32) {
        let [x, y, z] = cell(self.pos);
        let below = world.is_solid(x, y - 1, z);
        let pull = if below { 6.0 } else { 14.0 };
        self.vel[0] += (x as f32 + 0.5 - self.pos[0]) * pull * dt;
        self.vel[2] += (z as f32 + 0.5 - self.pos[2]) * pull * dt;
    }
}
