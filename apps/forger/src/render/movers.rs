//! Turns everything that moves into triangles of the terrain format, new
//! for every picture.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::bowmen::Bowman;
use super::support::Support;
use super::motion::{Marks, Whose};
use crate::angling::Angling;
use crate::block;
use crate::session::Shown;
use crate::math::*;
use crate::mesh::{self, FLOATS_PER_VERTEX};
use crate::physics::bodies::{Bodies, Body, Kind};
use crate::physics::train::Seen;
use crate::physics::Cell;
use crate::textures::{self, Face};
use crate::world::World;

/// The six sides: outward normal, direction of U, direction of V upwards.
const SIDES: [(V3, V3, V3, Face); 6] = [
    ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], Face::Top),
    ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], Face::Bottom),
    ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0], Face::East),
    ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], Face::West),
    ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], Face::South),
    ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], Face::North),
];

#[derive(Default)]
pub struct Movers {
    traffic: mesh::airlane::Traffic,
    pub study: Option<crate::demo::study::Frame>,
    pub vertices: Vec<f32>,
    pub marks: Marks,
    pub(super) low: Vec<super::close_shadow::Shape>,
    /// See `Weather::wind`.
    pub wind: [f32; 2],
    /// Where the picture is taken from.
    pub eye: V3,
    pub gaze: super::detail::Gaze,
    /// Meshes of falling trees in their old place, by number of the body.
    trees: BTreeMap<u32, Vec<f32>>,
    /// Shapes of furniture: by cell while it falls, by material as a thing.
    pieces: BTreeMap<block::Id, Vec<f32>>,
    things: BTreeMap<block::Id, Vec<f32>>,
    pub(super) skin: super::skin::Skin,
    /// What living things are made of.
    pub grains: super::living::Grains,
    ropes: super::beasts::Ropes,
    pub(super) footing: super::footing::Footing,
    pub(super) wheel: Vec<f32>,
    tackle: super::tackle::Tackle,
    /// The own hands at work.
    pub grasp: super::grasp::Grasp,
    pub insects: super::insects::Insects,
    tracks: crate::prints::Tracks,
    pub damp: super::damp::Damp,
    then: u32,
    /// The place where people sit side by side.
    pub(super) bench: Option<crate::land::cove::Cove>,
    /// Direction to the sun, and what the sky does to prints.
    pub sun: V3,
    pub sky: crate::prints::Sky,
}

/// A tile of the atlas, or a part of it, in the order u0, v0, u1, v1.
fn tile(id: block::Id, part: f32) -> [f32; 4] {
    let (u0, v0, u1, v1) = textures::block_uv(id);
    [u0, v0, u0 + (u1 - u0) * part, v0 + (v1 - v0) * part]
}

impl Movers {
    /// Tell whose triangles follow, so that they are found in the next picture.
    pub fn mark(&mut self, whose: Whose) {
        self.marks.push((whose, self.vertices.len()));
        self.grains.wet = self.damp.of(whose);
    }

    pub fn vertex(&mut self, p: V3, uv: [f32; 2], light: f32, n: V3, through: f32) {
        self.vertices.extend_from_slice(&[p[0], p[1], p[2], uv[0], uv[1], light, n[0], n[1], n[2], through]);
    }

    /// A box around `middle`. `sides` has a bit per side to draw.
    pub fn cuboid(&mut self, middle: V3, turn: &Turn, half: V3, id: block::Id, part: f32, sides: u8) {
        let light = if id == block::TORCH || id == block::LAVA || id == textures::FLAME || id == textures::GLOW { 5.0 } else { 0.95 };
        for (i, (n, u, v, face)) in SIDES.into_iter().enumerate() {
            if sides >> i & 1 == 0 {
                continue;
            }
            let [u0, v0, u1, v1] = tile(textures::face_block_id(id, face), part);
            let normal = turn.apply(n);
            let corner = |a: f32, b: f32| {
                let local = [0, 1, 2].map(|k| (n[k] + u[k] * a + v[k] * b) * half[k]);
                add(middle, turn.apply(local))
            };
            // A negative U marks finished texture coordinates.
            let low = [(-1.0, -1.0, -u0, v1), (1.0, -1.0, -u1, v1), (1.0, 1.0, -u1, v0), (-1.0, 1.0, -u0, v0)];
            for k in [0, 1, 2, 0, 2, 3] {
                let (a, b, tu, tv) = low[k];
                self.vertex(corner(a, b), [tu, tv], light, normal, 0.0);
            }
        }
    }

    /// A shape around its middle, turned and in another size.
    pub(super) fn shape(&mut self, mesh: &[f32], pos: V3, turn: &Turn, size: f32) {
        for v in mesh.chunks_exact(FLOATS_PER_VERTEX) {
            let p = add(pos, turn.apply(scale([v[0], v[1], v[2]], size)));
            let n = turn.apply([v[6], v[7], v[8]]);
            self.vertices.extend_from_slice(&[p[0], p[1], p[2], v[3], v[4], v[5], n[0], n[1], n[2], v[9]]);
        }
    }

    /// A piece of furniture that lies around.
    fn thing(&mut self, id: block::Id, pos: V3, turn: &Turn, half: f32) {
        let mesh = self.things.remove(&id).unwrap_or_else(|| {
            let mut mesh = mesh::furniture::shown(id);
            let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
            for v in mesh.chunks_exact(FLOATS_PER_VERTEX) {
                (0..3).for_each(|k| (low[k], high[k]) = (low[k].min(v[k]), high[k].max(v[k])));
            }
            let wide = if id == block::EGG { 0.75 } else { 2.6 };
            let most = (0..3).map(|k| high[k] - low[k]).fold(0.1, f32::max);
            for v in mesh.chunks_exact_mut(FLOATS_PER_VERTEX) {
                (0..3).for_each(|k| v[k] = (v[k] - (low[k] + high[k]) * 0.5) * wide / most);
            }
            // What is flat lies on its broad side.
            let thin = |k: usize| high[k] - low[k];
            if thin(0).min(thin(2)) < thin(1) * 0.6 {
                let side = if thin(0) < thin(2) { 0 } else { 2 };
                for v in mesh.chunks_exact_mut(FLOATS_PER_VERTEX) {
                    for at in [0, 6] {
                        (v[at + 1], v[at + side]) = (v[at + side], -v[at + 1]);
                    }
                }
            }
            mesh
        });
        // Its lowest point is just above what it lies on, flat things would
        // sink into the ground here and there.
        let low = mesh.chunks_exact(FLOATS_PER_VERTEX).map(|v| turn.apply([v[0], v[1], v[2]])[1]).fold(0.0, f32::min);
        self.shape(&mesh, add(pos, [0.0, 0.03 - half * (0.94 + low), 0.0]), turn, half);
        self.things.insert(id, mesh);
    }

    pub fn build(&mut self, world: &World, bodies: &Bodies, lifts: &crate::machines::lift::Lifts, life: &crate::life::Life, people: &[Shown], cars: &[Seen], angling: &Angling, rods: &[(u32, V3, V3)], archery: &crate::archery::Archery, bowmen: &[Bowman], me: (u32, V3, V3), now: u32) {
        self.vertices.clear();
        self.marks.clear();
        self.low.clear();
        self.grains.clear();
        self.grains.wet = self.damp.land;
        if let Some(frame) = self.study.take() {
            let simple = frame.simple;
            self.show_study(frame, now);
            if simple { self.grains.tufts.clear(); }
        }
        self.bench = world.lines.cove();
        let creatures = &life.creatures[..];
        let dt = now.wrapping_sub(self.then).min(250) as f32 * 0.001;
        for c in creatures {
            let tall = c.size().1;
            self.damp.step(Whose::Creature(c.id), super::damp::open(world, c.pos, tall), super::damp::soaked(world, c.pos, tall), dt);
        }
        // Seen from outside, the own figure is among the people too.
        for (id, pos) in people.iter().filter(|p| p.id != me.0).map(|p| (p.id, p.pos)).chain([(me.0, me.1)]) {
            self.damp.step(Whose::Person(id), super::damp::open(world, pos, 1.8), super::damp::soaked(world, pos, 1.8), dt);
        }
        self.damp.done();
        self.damp.own = self.damp.of(Whose::Person(me.0));
        for c in creatures.iter().filter(|c| !self.gaze.misses(c.pos)).collect::<Vec<_>>() {
            let pose = c.shown_in(world);
            let c = pose.as_ref();
            self.mark(Whose::Creature(c.id));
            if let Some(at) = crate::life::errand::lantern(c) {
                let turn = Turn::facing(c.ahead);
                self.cuboid(at, &turn, [0.05, 0.075, 0.05], textures::GLOW, 1.0, 0x3F);
                for up in [-0.09, 0.09] {
                    self.cuboid(add(at, [0.0, up, 0.0]), &turn, [0.065, 0.015, 0.065], block::COAL_ORE, 0.2, 0x3F);
                }
                self.cuboid(add(at, [0.0, 0.15, 0.0]), &turn, [0.008, 0.05, 0.008], block::COAL_ORE, 0.1, 0x3F);
            }
            if c.species.is_desert() {
                let first = self.vertices.len() / FLOATS_PER_VERTEX;
                self.beast_on(c, now, world);
                if c.grounded && length(sub(c.pos, self.eye)) < 12.0 {
                    let count = self.vertices.len() / FLOATS_PER_VERTEX - first;
                    self.low.push((c.pos, first as i32, count as i32));
                }
            } else {
                self.walker(world, c, now);
            }
        }
        for p in people {
            if self.gaze.misses(p.pos) {
                continue;
            }
            self.mark(Whose::Person(p.id));
            if let Some(berth) = p.bed.and_then(|bed| crate::sim::beds::berth(world, bed)) {
                self.sleeper(p, berth, now);
                continue;
            }
            let pull = archery.pull(p.id);
            let swims = crate::angling::dives(world, p.pos);
            let start = self.vertices.len();
            self.person(p, pull, swims, now);
            if !swims && !self.bench.is_some_and(|c| c.sits(p.pos).is_some()) {
                if let Some(ground) = Support::new(world, p.pos, self.eye) {
                    let hands = pull > 0.0 || rods.iter().any(|r| r.0 == p.id);
                    ground.dress(&mut self.vertices[start..], None, hands);
                }
            }
        }
        if self.low.len() > 2 {
            let distance = |pos| { let d = sub(pos, self.eye); dot(d, d) };
            self.low.sort_unstable_by(|a, b| distance(a.0).total_cmp(&distance(b.0)));
        }
        self.footing.sweep(now);
        let mut hands = alloc::vec![me];
        hands.extend(people.iter().map(|p| (p.id, p.pos, crate::net::server::turned(p.yaw))));
        self.ropes.step(world, creatures, &hands, now);
        self.mark(Whose::Group(0));
        self.ropes.draw(&mut self.vertices);
        if let Some(town) = world.lines.ford.as_deref() {
            let marks = &mut self.marks;
            let gaze = self.gaze;
            self.traffic.draw(&mut self.vertices, world, town, self.eye, now,
                |car, offset| marks.push((car.map_or(Whose::Still, |n| Whose::Group(9 + n)), offset)),
                |pos| gaze.misses(pos));
        }
        self.mark(Whose::Group(1));
        self.fly(now);
        self.mark(Whose::Group(2));
        for f in &angling.shoal.fish {
            self.fish(f);
        }
        let mut tackle = core::mem::take(&mut self.tackle);
        tackle.step(world, angling, rods, now);
        self.mark(Whose::Group(3));
        self.gear(&tackle, angling, rods);
        self.tackle = tackle;
        let mut tracks = core::mem::take(&mut self.tracks);
        let dt = now.wrapping_sub(self.then).min(250) as f32 * 0.001;
        self.then = now;
        tracks.step(world, creatures, &hands, self.sky, dt);
        self.mark(Whose::Still);
        self.prints(&tracks.prints);
        self.prints(&crate::prints::trail(world, &life.trail));
        self.tracks = tracks;
        self.mark(Whose::Group(4));
        self.archers(archery, life, bowmen);
        self.grasp(world, now);
        self.mark(Whose::Group(5));
        self.machines(world, lifts, now);
        for car in cars {
            self.mark(Whose::Car(car.id));
            self.vehicle(car);
        }
        self.trees.retain(|id, _| bodies.bodies.iter().any(|b| b.id == *id));
        for ship in &bodies.moored.ships {
            self.mark(Whose::Body(ship.body.id));
            self.blocks(&ship.body, now);
        }
        for body in &bodies.bodies {
            self.mark(Whose::Body(body.id));
            if body.tips.is_some() && !self.trees.contains_key(&body.id) {
                self.trees.insert(body.id, tree(world.seed, body));
            }
            match self.trees.get(&body.id).filter(|mesh| !mesh.is_empty()) {
                Some(mesh) => {
                    self.vertices.reserve(mesh.len());
                    for v in mesh.chunks_exact(FLOATS_PER_VERTEX) {
                        let p = body.point([v[0], v[1], v[2]]);
                        let n = body.turn.apply([v[6], v[7], v[8]]);
                        // Without the wind of a standing tree.
                        self.vertices.extend_from_slice(&[p[0], p[1], p[2], v[3], v[4], v[5], n[0], n[1], n[2], v[9].min(0.09)]);
                    }
                }
                None => self.blocks(body, now),
            }
        }
        for &(cell, id, since) in &world.swinging {
            self.mark(Whose::Cell(0, cell));
            mesh::furniture::swinging(&mut self.vertices, world, cell, id, since / World::SWING);
        }
        for c in &bodies.cubes {
            self.mark(Whose::Thing(c.key));
            let (pos, part) = match c.kind {
                Kind::Loose => (c.pos, 1.0),
                Kind::Chip => (c.pos, 0.25),
                Kind::Item => (c.pos, 1.0),
            };
            if c.kind == Kind::Item && block::is_thing(c.id) {
                self.thing(c.id, pos, &c.turn, c.half);
                continue;
            }
            // Chips shrink away at the end.
            let left = if c.kind == Kind::Chip { (0.9 + c.half * 9.0 - c.age).min(0.3) / 0.3 } else { 1.0 };
            if c.kind == Kind::Chip {
                self.fragment(pos, &c.turn, c.half * 1.25 * left.max(0.0), c.id, c.key);
                continue;
            }
            self.cuboid(pos, &c.turn, [c.half * left.max(0.0); 3], c.id, part, 0x3F);
        }
    }

    /// A piece of a broken block, each in a shape of its own.
    pub(super) fn fragment(&mut self, pos: V3, turn: &Turn, half: f32, id: block::Id, number: u32) {
        if half <= 0.0 {
            return;
        }
        let light = if id == block::TORCH || id == block::LAVA { 5.0 } else { 0.95 };
        let kind = super::debris::piece(id);
        let through = if kind == super::debris::Piece::Leaf { block::translucency(id) } else { 0.0 };
        for (p, n, [s, t]) in super::debris::shape(kind, number, half) {
            // Each shows another part of the picture.
            let (u0, v0, u1, v1) = textures::block_uv(textures::face_block_id(id, if n[1] > 0.5 { Face::Top } else { Face::North }));
            let (a, b) = ((number % 7) as f32 * 0.1, (number / 7 % 7) as f32 * 0.1);
            let uv = [-(u0 + (u1 - u0) * (a + s * 0.3)), v0 + (v1 - v0) * (b + t * 0.3)];
            self.vertex(add(pos, turn.apply(p)), uv, light, turn.apply(n), through);
        }
    }

    /// Cloth of a ship, filled by the wind that blows on it.
    fn sail(&mut self, body: &Body, cell: Cell, id: block::Id, now: u32) {
        let part = |c: Cell| body.parts.iter().find(|p| p.0 == c).map_or(block::AIR, |p| p.1);
        let Some(sheet) = mesh::rigging::Sheet::of(cell, id, part) else { return };
        let blown = dot(body.turn.apply(sheet.normal()), [self.wind[0], 0.0, self.wind[1]]);
        let belly = (blown * 2.6).clamp(-1.0, 1.0);
        let mut cloth = Vec::new();
        sheet.cloth(&mut cloth, belly, 0.001 + (now % 628_318) as f32 * 0.01);
        self.shape(&cloth, body.place(cell), &body.turn, 1.0);
    }

    fn blocks(&mut self, body: &Body, now: u32) {
        let own: alloc::collections::BTreeSet<_> = body.parts.iter().filter(|(_, id)| !block::is_transparent(*id)).map(|(c, _)| *c).collect();
        for &(c, id) in &body.parts {
            if block::item(id) == block::SAIL {
                self.sail(body, c, id, now);
                continue;
            }
            let torch = matches!(id, block::TORCH | block::TORCH_OUT);
            if block::is_furniture(id) || torch {
                let mesh = self.pieces.remove(&id).unwrap_or_else(|| {
                    let mut mesh = Vec::new();
                    if torch { mesh::torch::torch(&mut mesh, [0; 3], id == block::TORCH) } else { mesh = mesh::furniture::single(id) }
                    mesh.chunks_exact_mut(FLOATS_PER_VERTEX).for_each(|v| (0..3).for_each(|k| v[k] -= 0.5));
                    mesh
                });
                self.shape(&mesh, body.place(c), &body.turn, 1.0);
                self.pieces.insert(id, mesh);
                continue;
            }
            let mut sides = 0;
            for (i, (n, ..)) in SIDES.iter().enumerate() {
                let next = [c[0] + n[0] as i32, c[1] + n[1] as i32, c[2] + n[2] as i32];
                sides |= (!own.contains(&next) as u8) << i;
            }
            let (half, low) = match id {
                id if block::is_slim(id) => ([0.42, 0.07, 0.42], 0.43),
                _ => ([0.5; 3], 0.0),
            };
            let sides = if low > 0.0 { 0x3F } else { sides };
            self.cuboid(sub(body.place(c), [0.0, low, 0.0]), &body.turn, half, id, 1.0, sides);
        }
    }
}

/// The round shape a tree had while it stood. Empty if it had none.
fn tree(seed: u32, body: &Body) -> Vec<f32> {
    let mut alone = World::new(seed);
    let base = body.pivot[1] as i32;
    for &([x, y, z], id) in &body.parts {
        alone.bare_chunk(x, z);
        alone.set_block(x, y, z, id);
        if y == base && id == block::WOOD_LOG {
            // The shape of a trunk begins on grass.
            alone.set_block(x, y - 1, z, block::GRASS);
        }
    }
    let mut out = Vec::new();
    let keys: Vec<_> = alone.chunks.keys().copied().collect();
    for (cx, cz) in keys {
        let mesh = mesh::build_chunk_mesh(&alone, cx, cz);
        // Cutout sprays need their own shader. Keep the solid branch mesh during the fall.
        let (first, count) = mesh.ranges.all(mesh::Kind::Terrain);
        let terrain = &mesh.vertices[first as usize * FLOATS_PER_VERTEX..(first + count) as usize * FLOATS_PER_VERTEX];
        for triangle in terrain.chunks_exact(3 * FLOATS_PER_VERTEX) {
            let height = |i: usize| triangle[i * FLOATS_PER_VERTEX + 1];
            let ground = (0..3).all(|i| height(i) <= base as f32 + 0.35) && triangle[7] > 0.5
                || (0..3).all(|i| height(i) <= base as f32 + 0.001);
            if !ground {
                out.extend_from_slice(triangle);
            }
        }
    }
    let fixed = out.chunks_exact(FLOATS_PER_VERTEX).all(|v| v[3] < 0.0);
    if fixed { out } else { Vec::new() }
}

impl Movers {
    fn show_study(&mut self, frame: crate::demo::study::Frame, now: u32) {
        use crate::life::{Creature, Species};
        let t = frame.seconds;
        // Walk up to the camera and settle before the greeting. Both
        // comparison groups stay on their marks in the timing scene.
        let height = |x, z| frame.meadow.as_ref().map_or(frame.at[1], |field| field.height(x, z));
        for i in 0..if frame.twenty { 20 } else { 2 } {
            let human = i % 2 == 0;
            let at = if frame.twenty {
                [(i % 5) as f32 * 2.2 - 4.4, 0.0, (i / 5) as f32 * 2.75]
            } else if human {
                [0.8, 0.0, 0.0]
            } else {
                [-0.8, 0.0, 0.0]
            };
            let ahead = if human { [0.0, 0.0, -1.0] } else { normalize([0.85, 0.0, -0.55]) };
            let ahead = frame.yaw.apply(ahead);
            let stop = add(frame.at, frame.yaw.apply(at));
            let start = sub(stop, scale(ahead, 1.4));
            let grade = (height(stop[0], stop[2]) - height(start[0], start[2])) / 1.4;
            // Pace follows the surface. Both models receive horizontal
            // travel, just like creatures in the running simulation.
            let surface = sqrt(1.0 + grade * grade);
            let pace = 1.0 / (surface * (1.0 + grade.max(0.0)));
            let left = if frame.twenty { 0.0 } else { (1.6 - t * pace).max(0.0) };
            let walk = (left * 2.5).min(1.0);
            let remaining = if left > 0.4 { left - 0.2 } else { 1.25 * left * left };
            let stride = 1.4 - remaining;
            let mut pos = sub(stop, scale(ahead, remaining));
            pos[1] = height(pos[0], pos[2]);
            let id = u32::MAX - i;
            self.mark(Whose::Creature(id));
            let time = t + i as f32 * 0.17;
            let graze = (sin_cos(time * 1.4).0 * 1.6).clamp(0.0, 1.0) * (1.0 - walk);
            if frame.previous {
                let mut c = Creature::shown(id, if human { Species::Villager } else { Species::Deer }, pos);
                c.ahead = ahead;
                c.nod = graze;
                c.still = 1.0 - walk;
                c.stride = stride;
                self.creature(&c, now);
                continue;
            }
            let far = length(sub(pos, self.eye));
            let sides = if frame.simple || far > 15.0 { 5 } else if far > 6.0 { 8 } else { 12 };
            let on = super::skin::Stand { pos, turn: Turn::facing(ahead), size: 1.0, hurt: false, sides };
            let mut ground = super::stance::Ground::sample(&on, &height);
            ground.turf = frame.meadow.is_some();
            if human {
                self.tailor(&on, time, stride, walk, sin_cos(time * 0.64).0, frame.mouth, frame.wet, frame.wind, &ground);
            } else {
                self.stag(&on, time, stride, walk, graze, frame.wet, frame.wind, &ground);
            }
        }
    }
}
