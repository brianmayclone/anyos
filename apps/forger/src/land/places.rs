//! Villages, towers and temples, one at most in every square of the map.

use super::{crypt, dice, line, mix, noise2d, wild, Origin, Region};
use crate::block;
use crate::world::{Chunk, SEA_LEVEL};

/// Side of a square with one place at most.
pub(super) const SQUARE: i32 = 192;
/// A place and the ground levelled around it stay this far inside.
pub(super) const INSIDE: i32 = 48;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Village,
    /// What is left of a watchtower.
    Tower,
    Temple,
}

#[derive(Clone, Copy, Debug)]
pub struct Site {
    pub kind: Kind,
    pub pos: [i32; 3],
    pub(super) seed: u32,
    /// Trains stop here.
    pub station: bool,
}

impl Site {
    /// The level part and how far the slope around it goes.
    fn size(&self) -> (f32, f32) {
        match self.kind {
            Kind::Village if self.station => (37.0, 10.0),
            Kind::Village => (26.0, 18.0),
            Kind::Tower => (6.0, 7.0),
            Kind::Temple => (12.0, 9.0),
        }
    }

    /// 1 on the level part, less on the slope and 0 outside.
    pub fn reach(&self, x: i32, z: i32) -> f32 {
        let (dx, dz) = ((x - self.pos[0]) as f32, (z - self.pos[2]) as f32);
        let (flat, slope) = self.size();
        let far = dx * dx + dz * dz;
        if far > (flat + slope) * (flat + slope) {
            return 0.0;
        }
        let t = 1.0 - ((crate::math::sqrt(far) - flat) / slope).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

/// The square of the map a column is in.
pub fn square(x: i32, z: i32) -> (i32, i32) {
    (x.div_euclid(SQUARE), z.div_euclid(SQUARE))
}

/// The place whose ground reaches this column.
pub fn near(o: impl Into<Origin>, x: i32, z: i32) -> Option<Site> {
    let (rx, rz) = square(x, z);
    site(o.into(), rx, rz)
}

pub fn site(o: Origin, rx: i32, rz: i32) -> Option<Site> {
    if let Some(stop) = line::site(o, rx, rz) {
        return stop;
    }
    found(o, rx, rz).filter(|s| !line::quiet(o, rx, rz, s.kind))
}

fn found(Origin { seed, .. }: Origin, rx: i32, rz: i32) -> Option<Site> {
    let n = dice(seed, rx, rz, 10);
    let room = (SQUARE - 2 * INSIDE) as u32;
    // Look at a few spots for a level one.
    for i in 0..4 {
        let n = mix(n.wrapping_add(i * 7919));
        let x = rx * SQUARE + INSIDE + (n % room) as i32;
        let z = rz * SQUARE + INSIDE + (n / room % room) as i32;
        let middle = wild(seed, x, z);
        if middle.height < SEA_LEVEL + 3 || middle.height > 100 {
            continue;
        }
        let spread = |r: i32| {
            let around = [(r, 0), (-r, 0), (0, r), (0, -r), (r, r), (-r, r), (r, -r), (-r, -r)];
            around.into_iter().map(|(dx, dz)| wild(seed, x + dx, z + dz).height - middle.height)
        };
        let calm = spread(18).all(|d| d.abs() <= 6) && spread(18).all(|d| middle.height + d > SEA_LEVEL);
        let kind = match middle.region {
            Region::Desert if spread(12).all(|d| d.abs() < 8) => Kind::Temple,
            Region::Desert => continue,
            Region::Mountains => Kind::Tower,
            _ if calm && n >> 28 < 12 => Kind::Village,
            _ if i == 3 && spread(6).all(|d| d.abs() < 5) => Kind::Tower,
            _ => continue,
        };
        return Some(Site { kind, pos: [x, middle.height, z], seed: mix(n), station: false });
    }
    None
}

/// The part of a chunk being built. Places outside of it are left out.
pub(super) struct Plot<'a> {
    chunk: &'a mut Chunk,
    corner: [i32; 2],
    seed: u32,
}

impl Plot<'_> {
    pub(super) fn put(&mut self, x: i32, y: i32, z: i32, id: block::Id) {
        let (lx, lz) = (x - self.corner[0], z - self.corner[1]);
        if (0..16).contains(&lx) && (0..16).contains(&lz) && (1..250).contains(&y) {
            self.chunk.set(lx as usize, y as usize, lz as usize, id);
        }
    }

    fn get(&self, x: i32, y: i32, z: i32) -> block::Id {
        let (lx, lz) = (x - self.corner[0], z - self.corner[1]);
        if (0..16).contains(&lx) && (0..16).contains(&lz) { self.chunk.get(lx as usize, y as usize, lz as usize) } else { block::AIR }
    }

    /// Old walls: mostly the one stone, sometimes another.
    pub(super) fn worn(&self, x: i32, y: i32, z: i32, one: block::Id, other: block::Id) -> block::Id {
        if dice(self.seed ^ y as u32, x, z, 11) % 5 == 0 { other } else { one }
    }
}

pub fn build(land: u8, site: &Site, x0: i32, z0: i32, chunk: &mut Chunk) {
    let [x, _, z] = site.pos;
    if x - x0 > 48 || x0 - x > 32 || z - z0 > 48 || z0 - z > 32 {
        return;
    }
    let mut plot = Plot { chunk, corner: [x0, z0], seed: site.seed };
    match site.kind {
        Kind::Village => village(&mut plot, site),
        Kind::Tower => tower(&mut plot, site),
        Kind::Temple => temple(&mut plot, site),
    }
    match site.kind {
        Kind::Tower if land >= crypt::SINCE => crypt::below(&mut plot, site),
        Kind::Temple if land >= crypt::SINCE => plot.put(site.pos[0], site.pos[1] + 1, site.pos[2] - 2, crypt::chest(0)),
        _ => {}
    }
}

/// Middle of the houses from the well, and the axis their door looks along.
const HOUSES: [(i32, i32, bool); 8] =
    [(8, 8, true), (-8, 9, true), (9, -8, true), (-8, -8, true), (8, 19, true), (-8, -19, true), (19, -8, false), (-19, 8, false)];

/// A house of a village, for those who live there.
#[derive(Clone, Copy, Debug)]
pub struct House {
    pub number: u8,
    middle: [i32; 3],
    /// Side of the door.
    door: [i32; 2],
    /// Its looks.
    n: u32,
}

impl House {
    /// Half of the length on both axes.
    fn half(&self) -> (i32, i32) {
        if self.n >> 4 & 1 == 0 { (3, 4) } else { (4, 3) }
    }

    /// Walls, corners, roof and foundation.
    fn stuff(&self) -> [block::Id; 4] {
        [
            [block::WOOD_PLANKS, block::WOOD_LOG, block::BRICK, block::COBBLESTONE],
            [block::BRICK, block::WOOD_LOG, block::WOOD_PLANKS, block::STONE],
            [block::COBBLESTONE, block::WOOD_LOG, block::WOOD_PLANKS, block::COBBLESTONE],
            [block::CLAY, block::WOOD_LOG, block::WOOD_PLANKS, block::COBBLESTONE],
        ][self.n as usize % 4]
    }

    /// Height of the walls.
    fn tall(&self) -> i32 {
        4 + (self.n >> 6 & 1) as i32
    }

    /// The free cell in front of the door.
    pub fn step(&self) -> [i32; 3] {
        let ([x, h, z], (rx, rz), [dx, dz]) = (self.middle, self.half(), self.door);
        [x + dx * (rx + 1), h + 1, z + dz * (rz + 1)]
    }

    /// A free cell inside.
    pub fn bed(&self) -> [i32; 3] {
        let [x, h, z] = self.middle;
        [x, h + 1, z]
    }
}

/// All houses, without the places that are gardens.
pub fn houses(site: &Site) -> impl Iterator<Item = House> + '_ {
    let [x, h, z] = site.pos;
    let village = site.kind == Kind::Village;
    HOUSES.into_iter().enumerate().filter(move |_| village).filter_map(move |(i, (dx, dz, along_x))| {
        let n = mix(site.seed ^ (i as u32 + 1).wrapping_mul(0x9E37_79B9));
        // The door looks to the nearer way.
        let door = if along_x { [-dx.signum(), 0] } else { [0, -dz.signum()] };
        (n % 100 < 82).then_some(House { number: i as u8, middle: [x + dx, h, z + dz], door, n: n >> 8 })
    })
}

fn village(p: &mut Plot, site: &Site) {
    let [x, h, z] = site.pos;
    // Two ways that cross at the well.
    for d in -25i32..=25 {
        for w in -1i32..=1 {
            for (px, pz) in [(x + d, z + w), (x + w, z + d)] {
                let n = dice(p.seed, px, pz, 12) % 8;
                let ragged = d.abs() > 21 && n < 4 || w != 0 && n == 0;
                if !ragged {
                    p.put(px, h, pz, if n < 3 { block::COBBLESTONE } else { block::GRAVEL });
                }
            }
        }
    }
    well(p, x, h, z);
    for (i, (dx, dz, _)) in HOUSES.into_iter().enumerate() {
        match houses(site).find(|house| house.number as usize == i) {
            Some(home) => house(p, &home),
            None => garden(p, [x + dx, h, z + dz]),
        }
    }
    for (dx, dz) in [(3, 13), (-3, -13), (13, -3), (-13, 3), (3, 24), (-3, -24), (24, 3), (-24, -3)] {
        lantern(p, x + dx, h, z + dz);
    }
}

fn well(p: &mut Plot, x: i32, h: i32, z: i32) {
    for dx in -2i32..=2 {
        for dz in -2i32..=2 {
            let edge = dx.abs() == 2 || dz.abs() == 2;
            let corner = dx.abs() == 2 && dz.abs() == 2;
            for y in h - 4..=h {
                p.put(x + dx, y, z + dz, if edge || y == h - 4 { block::COBBLESTONE } else { block::WATER });
            }
            if edge {
                p.put(x + dx, h + 1, z + dz, block::COBBLESTONE);
            }
            if corner {
                p.put(x + dx, h + 2, z + dz, block::WOOD_LOG);
                p.put(x + dx, h + 3, z + dz, block::WOOD_LOG);
            }
            p.put(x + dx, h + 4, z + dz, block::WOOD_PLANKS);
            if !edge {
                p.put(x + dx, h + 5, z + dz, block::WOOD_PLANKS);
            }
        }
    }
}

fn lantern(p: &mut Plot, x: i32, h: i32, z: i32) {
    p.put(x, h + 1, z, block::COBBLESTONE);
    p.put(x, h + 2, z, block::WOOD_LOG);
    p.put(x, h + 3, z, block::TORCH);
}

fn garden(p: &mut Plot, [x, h, z]: [i32; 3]) {
    for dx in -3i32..=3 {
        for dz in -3i32..=3 {
            if dx.abs() == 3 || dz.abs() == 3 {
                if dx != 0 && dz != 0 {
                    p.put(x + dx, h + 1, z + dz, block::LEAVES);
                }
            } else if dx == 0 {
                p.put(x + dx, h, z + dz, block::WATER);
            } else {
                p.put(x + dx, h, z + dz, block::DIRT);
            }
        }
    }
}

fn house(p: &mut Plot, home: &House) {
    let House { middle: [x, h, z], door, n, .. } = *home;
    let [wall, post, roof, base] = home.stuff();
    // The ridge runs along the longer side.
    let (rx, rz) = home.half();
    let along_x = rx > rz;
    let tall = home.tall();
    for dx in -rx - 1..=rx + 1 {
        for dz in -rz - 1..=rz + 1 {
            let (px, pz) = (x + dx, z + dz);
            let inside = dx.abs() <= rx && dz.abs() <= rz;
            let edge = inside && (dx.abs() == rx || dz.abs() == rz);
            let corner = dx.abs() == rx && dz.abs() == rz;
            let (across, half) = if along_x { (dz.abs(), rz) } else { (dx.abs(), rx) };
            // Height of the roof here, two blocks thick so that it holds.
            let rise = h + tall + 1 + half - across;
            if inside {
                for y in h - 3..h {
                    p.put(px, y, pz, base);
                }
                p.put(px, h, pz, if edge { base } else { block::WOOD_PLANKS });
                for y in h + 1..rise {
                    let gable = if along_x { dx.abs() == rx } else { dz.abs() == rz };
                    let window = !corner && (y - h == 2 || y - h == 3) && if dx.abs() == rx { dz.abs() == 1 } else { dx.abs() == 1 };
                    let id = if !(edge && y <= h + tall || gable) {
                        block::AIR
                    } else if corner {
                        post
                    } else if y == h + 1 {
                        base
                    } else if window {
                        block::GLASS
                    } else {
                        wall
                    };
                    p.put(px, y, pz, id);
                }
            }
            p.put(px, rise, pz, roof);
            if inside || across > half {
                p.put(px, rise - 1, pz, if inside { roof } else { block::AIR });
            }
        }
    }
    let (px, pz) = (x + door[0] * rx, z + door[1] * rz);
    p.put(px, h + 1, pz, block::AIR);
    p.put(px, h + 2, pz, block::AIR);
    p.put(px, h + 3, pz, wall);
    // The step in front of it, and light and a table inside.
    p.put(px + door[0], h, pz + door[1], block::COBBLESTONE);
    for y in h + 1..=h + 3 {
        p.put(px + door[0], y, pz + door[1], block::AIR);
    }
    let (bx, bz) = (x - door[0] * (rx - 1), z - door[1] * (rz - 1));
    let side = [door[1], door[0]];
    p.put(bx + side[0], h + 1, bz + side[1], block::WOOD_PLANKS);
    p.put(bx + side[0], h + 2, bz + side[1], block::TORCH);
    p.put(bx - side[0], h + 1, bz - side[1], if n >> 9 & 1 == 0 { block::WOOD_LOG } else { block::CLAY });
}

fn tower(p: &mut Plot, site: &Site) {
    let [x, h, z] = site.pos;
    for dx in -4i32..=4 {
        for dz in -4i32..=4 {
            let far = dx * dx + dz * dz;
            if far > 18 {
                continue;
            }
            let (px, pz) = (x + dx, z + dz);
            let wall = far > 9;
            for y in h - 4..=h {
                let id = p.worn(px, y, pz, block::COBBLESTONE, block::STONE);
                p.put(px, y, pz, id);
            }
            // One side has fallen further than the other.
            let broken = noise2d(px as f32 * 0.21 + site.seed as f32 % 97.0, pz as f32 * 0.21) * 4.0;
            let top = h + 9 + broken as i32 + dx;
            for y in h + 1..=h + 16 {
                let slit = wall && (dx == 0 || dz == 0) && (y - h) % 5 == 3;
                let gate = dz == 4 && dx.abs() <= 1 && y <= h + 3 || dz == 3 && dx.abs() <= 1 && y <= h + 3;
                let floor = !wall && y == h + 6 && top > y && dice(p.seed, px, pz, 13) % 4 != 0;
                let id = if wall && y <= top && !slit && !gate {
                    p.worn(px, y, pz, block::COBBLESTONE, block::STONE)
                } else if floor {
                    block::WOOD_PLANKS
                } else {
                    block::AIR
                };
                p.put(px, y, pz, id);
            }
        }
    }
    // Fallen stones, and what the guards left behind.
    for i in 0..14 {
        let n = dice(p.seed, i, 0, 14);
        let (dx, dz) = ((n % 17) as i32 - 8, (n / 17 % 17) as i32 - 8);
        if dx * dx + dz * dz > 26 && dx * dx + dz * dz < 64 && p.get(x + dx, h + 1, z + dz) == block::AIR && block::is_solid(p.get(x + dx, h, z + dz)) {
            p.put(x + dx, h + 1, z + dz, block::COBBLESTONE);
        }
    }
    for (dx, dz, id) in [(-1, -1, block::GOLD_ORE), (1, -1, block::IRON_ORE), (0, -2, block::CHARGE)] {
        p.put(x + dx, h + 1, z + dz, id);
    }
}

fn temple(p: &mut Plot, site: &Site) {
    let [x, h, z] = site.pos;
    const R: i32 = 10;
    for dx in -R..=R {
        for dz in -R..=R {
            let (px, pz) = (x + dx, z + dz);
            let far = dx.abs().max(dz.abs());
            for y in h - 5..=h {
                p.put(px, y, pz, block::SANDSTONE);
            }
            for i in 1..=R + 1 {
                let y = h + i;
                let shell = far <= R + 1 - i;
                // A hall, a passage to it and a shaft for the light.
                let hall = dx.abs() <= 3 && dz.abs() <= 3 && i <= 4;
                let passage = dx.abs() <= 1 && dz > 0 && i <= 3;
                let shaft = dx == 0 && dz == 0;
                let pillar = dx.abs() == 2 && dz.abs() == 2;
                let id = if !shell || (hall || passage || shaft) && !(pillar && i <= 4) {
                    block::AIR
                } else if i % 4 == 0 && far == R + 1 - i {
                    block::BRICK
                } else {
                    block::SANDSTONE
                };
                p.put(px, y, pz, id);
            }
        }
    }
    for (dx, dz) in [(-3, 0), (3, 0)] {
        p.put(x + dx, h + 1, z + dz, block::SANDSTONE);
        p.put(x + dx, h + 2, z + dz, block::TORCH);
    }
    p.put(x, h + 1, z - 3, block::GOLD_ORE);
    p.put(x, h + 2, z - 3, block::DIAMOND_ORE);
    p.put(x - 1, h + 1, z - 3, block::SANDSTONE);
    p.put(x + 1, h + 1, z - 3, block::SANDSTONE);
}

/// A body with four sides: rectangles below and above, of one stuff.
pub struct Shape {
    pub stuff: block::Id,
    pub middle: [f32; 2],
    /// Half the sides below and above.
    pub below: [f32; 2],
    pub above: [f32; 2],
    /// From where to where it goes up.
    pub height: [f32; 2],
}

/// What is seen of a place from afar.
pub fn shapes(site: &Site) -> alloc::vec::Vec<Shape> {
    let [x, h, z] = site.pos.map(|v| v as f32);
    let ground = h + 1.0;
    let mut out = alloc::vec::Vec::new();
    let mut add = |stuff, middle: [f32; 2], below, above, height: [f32; 2]| out.push(Shape { stuff, middle, below, above, height });
    match site.kind {
        Kind::Village => {
            for home in houses(site) {
                let ([mx, _, mz], (rx, rz)) = (home.middle, home.half());
                let middle = [mx as f32 + 0.5, mz as f32 + 0.5];
                let [wall, _, roof, _] = home.stuff();
                let half = [rx as f32 + 0.5, rz as f32 + 0.5];
                let eaves = ground + home.tall() as f32 - 0.5;
                add(wall, middle, half, half, [h, eaves]);
                // The ridge runs along the longer side.
                let ridge = if rx > rz { [half[0] + 1.0, 0.3] } else { [0.3, half[1] + 1.0] };
                add(roof, middle, [half[0] + 1.0, half[1] + 1.0], ridge, [eaves, eaves + rx.min(rz) as f32 + 1.5]);
            }
            let middle = [x + 0.5, z + 0.5];
            add(block::COBBLESTONE, middle, [2.5, 2.5], [2.5, 2.5], [h, ground + 1.0]);
            add(block::WOOD_LOG, middle, [1.9, 1.9], [1.9, 1.9], [ground + 1.0, ground + 3.0]);
            add(block::WOOD_PLANKS, middle, [2.5, 2.5], [1.2, 1.2], [ground + 3.0, ground + 5.0]);
        }
        Kind::Tower => add(block::COBBLESTONE, [x + 0.5, z + 0.5], [4.0, 4.0], [3.7, 3.7], [h, ground + 10.0]),
        Kind::Temple => add(block::SANDSTONE, [x + 0.5, z + 0.5], [10.5, 10.5], [0.5, 0.5], [h, ground + 10.5]),
    }
    out
}
