//! Space for a moving silhouette, separate from the feet used for stepping
//! over a ledge or passing a gate.

use super::{Creature, Species};
use crate::block;
use crate::math::*;
use crate::physics::Cell;
use crate::relief;
use crate::world::World;

impl Creature {
    // Half width, forward reach, rear reach, height. Include the sweep of
    // grazing necks, swinging legs, ears, horns and tails between poses.
    fn outline(&self) -> [f32; 4] {
        use Species::*;
        let dims = match self.species {
            Woolly => [0.52, 1.12, 0.79, 1.49],
            Shaggy => [0.62, 1.43, 1.02, 1.84],
            Deer => [0.32, 1.25, 0.87, 1.95],
            Boar => [0.41, 1.04, 0.82, 1.16],
            Wolf => [0.30, 1.09, 0.99, 1.17],
            // A rooster's curved tail reaches 0.53 before scaling.
            Hen => [0.26, 0.55, if self.farm.genes.female || self.growth() <= 0.75 { 0.38 } else { 0.55 }, 0.81],
            Hopper => [0.23, 0.47, 0.45, 0.81],
            Bat if self.roosts() => [0.10, 0.10, 0.10, 0.30],
            Bat => [0.41, 0.17, 0.15, 0.42],
            Olm => [0.10, 0.25, 0.37, 0.16],
            Blindfish => [0.09, 0.18, 0.24, 0.20],
            Snake => [0.29, 0.93, 0.93, 0.48],
            Scorpion => [0.25, 0.34, 0.34, 0.36],
            Spider => [0.59, 0.60, 0.50, 0.86],
            Husk => return [0.42, 1.05, 0.58, 1.93],
            // The back boot swings past 0.50 plus the sole with the knee bent.
            Villager => return [0.42, 0.55, 0.60, 1.94],
            Helper => return [0.42, 0.58, 0.52, 1.66],
        };
        let growth = self.growth();
        let size = growth * if self.farm.genes.female { 1.0 } else { 1.08 };
        let head = 1.0 + (1.0 - growth).max(0.0) * 0.45;
        let [side, front, back, up] = dims;
        [side * size, front * size * head, back * size, up * size * head]
    }

    /// Avoid planning a tight turn between two walls if a wider route exists.
    pub(super) fn narrow(&self, world: &World, [x, y, z]: Cell) -> u32 {
        if !self.is_animal() || self.outline()[1] < 0.5 {
            return 0;
        }
        let wall = |dx, dz| relief::blocks(world, x + dx, y, z + dz);
        if wall(-1, 0) && wall(1, 0) || wall(0, -1) && wall(0, 1) {
            12
        } else {
            0
        }
    }

    fn clear(&self, world: &World, pos: V3, ahead: V3) -> bool {
        // A large spider has to squeeze through a gap of one block, and bends
        // its legs there. Its feet alone decide where it can go.
        if self.species == Species::Spider && self.growth() > 1.2 {
            return true;
        }
        let [side, front, back, up] = self.outline();
        let [x, y, z] = pos;
        let [dx, _, dz] = ahead;
        // Project both ends onto the two grid axes. Only look in the part
        // above the feet, so standing on a seam never counts as a collision.
        let range = |at: f32, along: f32, across: f32| {
            let half = across.abs() * side;
            let a = along * front;
            let b = -along * back;
            floor(at + a.min(b) - half)..=floor(at + a.max(b) + half)
        };
        let xs = range(x, dx, dz);
        let zs = range(z, dz, dx);
        for gy in floor(y + 0.01)..=floor(y + up - 0.001) {
            for gz in zs.clone() {
                for gx in xs.clone() {
                    let fence_below = gy == floor(y + 0.01) && y - (gy as f32) < 0.45
                        && block::is_barrier(world.get_block(gx, gy - 1, gz));
                    if !fence_below && !relief::blocks(world, gx, gy, gz) {
                        continue;
                    }
                    // Rails stop at the edge of an open gate. Allow the same
                    // squeeze as fits() there, without shortening the reach
                    // of the head at a closed gate or at a solid wall.
                    let rail = if fence_below { gy - 1 } else { gy };
                    if block::item(world.get_block(gx, rail, gz)) == block::FENCE {
                        let gate = |x, z| block::set(world.get_block(x, rail, z))
                            .is_some_and(|s| s.item == block::PADDOCK && s.open);
                        if gate(floor(x), gz) || gate(gx, floor(z)) {
                            continue;
                        }
                    }
                    return false;
                }
            }
        }
        true
    }

    /// A step through a doorway needs room for the torso. Swinging arms
    /// should turn aside there without changing where somebody is going,
    /// whom they are aiming at, or which tree they are working on.
    pub fn shown_in(&self, world: &World) -> alloc::borrow::Cow<'_, Self> {
        let mut pose = alloc::borrow::Cow::Borrowed(self);
        if !self.is_animal() && !self.clear(world, self.pos, self.ahead) {
            pose.to_mut().turn_aside(world);
        }
        pose
    }

    /// Also used for a newly spawned creature or one loaded facing a wall.
    pub fn make_room(&mut self, world: &World) {
        if !self.is_down() && !self.clear(world, self.pos, self.ahead) {
            self.turn_aside(world);
        }
    }

    fn turn_aside(&mut self, world: &World) {
        let [x, _, z] = self.ahead;
        let side = [z, 0.0, -x];
        let mut turns = [
            [1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
            side,
            scale(side, -1.0),
            scale(self.ahead, -1.0),
        ];
        turns.sort_unstable_by(|a, b| dot(self.ahead, *b).total_cmp(&dot(self.ahead, *a)));
        for facing in turns {
            if self.clear(world, self.pos, facing) {
                self.ahead = facing;
                return;
            }
        }
        // The shoulder itself is in the wall. Only move locally, on the same
        // floor. Never turn a blocked stance into a fall or a jump through a wall.
        let here = cell(self.pos);
        let supported = world.is_solid(here[0], here[1] - 1, here[2]);
        for step in 1..=if self.is_animal() { 4 } else { 1 } {
            for [dx, dz] in [[1, 0], [-1, 0], [0, 1], [0, -1], [1, 1], [1, -1], [-1, 1], [-1, -1]] {
                let d = step as f32 * 0.125;
                let next = add(self.pos, [dx as f32 * d, 0.0, dz as f32 * d]);
                let [nx, ny, nz] = cell(next);
                if supported && !world.is_solid(nx, ny - 1, nz) || !self.fits(world, next) {
                    continue;
                }
                let tile = world.get_block(nx, ny, nz);
                let safe = match self.species {
                    Species::Olm | Species::Blindfish => tile == block::WATER,
                    Species::Bat => !matches!(tile, block::WATER | block::LAVA),
                    _ => tile != block::LAVA && (tile != block::WATER || world.get_block(here[0], here[1], here[2]) == block::WATER),
                };
                if !safe || !world.is_loaded(nx, nz) {
                    continue;
                }
                if let Some(&facing) = turns.iter().find(|&&f| self.clear(world, next, f)) {
                    self.ahead = facing;
                    self.pos = next;
                    return;
                }
            }
        }
    }

    /// The way through a gap of one block where a large spider is or which it
    /// is about to enter, and how far away this is in parts of its size.
    fn gap(&self, world: &World) -> Option<(V3, f32)> {
        let size = self.outline()[3];
        // It comes at a slant, the gap itself never lies at one.
        let [ax, _, az] = self.ahead;
        let along = if ax.abs() > az.abs() { [ax.signum(), 0.0, 0.0] } else { [0.0, 0.0, az.signum()] };
        // Itself, its head, its abdomen, and then what comes next.
        [0.0, 0.55, -0.65, 1.0].into_iter().find_map(|far| {
            let [x, y, z] = cell(add(self.pos, add([0.0, 0.05, 0.0], scale(along, far * size))));
            let wall = |dx, dz| relief::blocks(world, x + dx, y, z + dz);
            if wall(0, 0) {
                return None;
            }
            match (wall(-1, 0) && wall(1, 0), wall(0, -1) && wall(0, 1)) {
                (true, false) => Some(([0.0, 0.0, if self.ahead[2] < 0.0 { -1.0 } else { 1.0 }], far)),
                (false, true) => Some(([if self.ahead[0] < 0.0 { -1.0 } else { 1.0 }, 0.0, 0.0], far)),
                _ => None,
            }
        })
    }

    pub(super) fn settle(&mut self, world: &World, last: V3, facing: V3) {
        // Its legs bend in a gap, its head and its abdomen do not. So it goes
        // in straight, whatever it looks at, and never gets stuck by that.
        if let Some((way, far)) = (self.species == Species::Spider && self.growth() > 1.2).then(|| self.gap(world)).flatten() {
            if far > 0.6 {
                // It still has some steps to turn.
                self.ahead = normalize(add(scale(self.ahead, 0.45), scale(way, 0.55)));
                return;
            }
            // From here on a part of it is between the walls, and it is almost as
            // wide as the gap.
            self.ahead = way;
            let mut middle = self.pos;
            let across = if way[0] == 0.0 { 0 } else { 2 };
            middle[across] = floor(middle[across]) as f32 + 0.5;
            if self.fits(world, middle) {
                self.pos = middle;
            }
            return;
        }
        if self.clear(world, self.pos, self.ahead) {
            return;
        }
        if facing != self.ahead && self.clear(world, self.pos, facing) {
            self.ahead = facing;
            return;
        }
        // Slide along the wall. Keep the vertical motion (gravity, swimming).
        for axes in [&[0][..], &[2][..], &[0, 2][..]] {
            let mut next = self.pos;
            for &axis in axes {
                next[axis] = last[axis];
            }
            if next != self.pos && self.clear(world, next, facing) && self.fits(world, next) {
                // Let the legs start a jump before the muzzle reaches a
                // single step. A wall, fence or low ceiling still stops it.
                if self.grounded
                    && self.is_animal()
                    && !self.species.is_adrift()
                    && self.clear(world, add(self.pos, [0.0, 1.0, 0.0]), facing)
                    && self.fits(world, add(next, [0.0, 1.0, 0.0]))
                {
                    self.vel[1] = super::JUMP;
                }
                self.ahead = facing;
                self.pos = next;
                for &axis in axes {
                    self.vel[axis] = 0.0;
                }
                return;
            }
        }
        self.turn_aside(world);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field() -> World {
        let mut world = World::new(164);
        world.ensure_chunks_around(0, 0, 1);
        for z in -4..=4 {
            for x in -2..=2 {
                world.set_block(x, 150, z, block::BEDROCK);
                for y in 151..155 {
                    world.set_block(x, y, z, block::AIR);
                }
            }
        }
        world
    }

    #[test]
    fn slide_along_a_wall_and_reject_a_turn() {
        let mut world = field();
        for z in -4..=4 {
            for y in 151..155 {
                world.set_block(-1, y, z, block::STONE);
            }
        }
        let mut c = Creature::shown(1, Species::Shaggy, [0.8, 151.0, 0.5]);
        c.grounded = true;
        let old = c.pos;
        let along = c.ahead;
        c.pos = [0.56, 151.0, 0.3];
        c.ahead = [-1.0, 0.0, 0.0];
        c.settle(&world, old, along);
        assert_eq!(c.pos, [0.8, 151.0, 0.3]);
        assert_eq!(c.ahead, along);
        assert_eq!(c.vel[1], 0.0);
        c.ahead = [-1.0, 0.0, 0.0];
        c.make_room(&world);
        assert!(c.clear(&world, c.pos, c.ahead));
    }

    #[test]
    fn a_fence_is_not_a_step() {
        let mut world = field();
        let mut c = Creature::shown(1, Species::Wolf, [0.5, 151.0, 1.3]);
        c.grounded = true;
        for (block, jump) in [(block::FENCE, false), (block::STONE, true)] {
            world.set_block(0, 151, -1, block);
            let start = c.pos;
            c.pos[2] = 1.0;
            c.settle(&world, start, c.ahead);
            assert_eq!(c.pos, start);
            assert_eq!(c.vel[1] > 0.0, jump);
        }
    }

    #[test]
    fn only_an_open_gate_gives_way_at_the_shoulders() {
        let mut world = field();
        let c = Creature::shown(1, Species::Shaggy, [0.5, 151.0, 0.5]);
        for x in [-1, 1] {
            world.set_block(x, 151, -1, block::FENCE);
        }
        for open in [true, false] {
            let gate = block::Set { item: block::PADDOCK, direction: 0, second: false, open };
            world.set_block(0, 151, -1, block::set_cell(gate));
            assert_eq!(c.clear(&world, c.pos, c.ahead), open);
        }
    }

    #[test]
    fn a_large_spider_goes_straight_into_a_gap() {
        let mut world = field();
        for x in -2..=2 {
            for (y, z) in [(151, -1), (152, -1), (151, 1), (152, 1)] {
                world.set_block(x, y, z, block::STONE);
            }
        }
        let mut c = Creature::shown(1, Species::Spider, [0.5, 151.0, 0.5]);
        c.nature.stage = 3;
        assert!(c.growth() > 2.0);
        // Head and abdomen, without the legs.
        let trunk = |c: &Creature| {
            let size = c.outline()[3] / 0.86;
            let [ax, _, az] = c.ahead;
            (0..=20).all(|i| {
                let along = (-0.51 + 0.91 * i as f32 / 20.0) * size;
                [-0.22, 0.0, 0.22].iter().all(|side| {
                    let spot = [c.pos[0] + ax * along - az * side * size, c.pos[1] + 0.2, c.pos[2] + az * along + ax * side * size];
                    let [x, y, z] = cell(spot);
                    !relief::blocks(&world, x, y, z)
                })
            })
        };
        // Already inside, whatever it looked at: right after one step.
        for (off, look) in [(0.5, [0.6, 0.0, 0.8]), (0.5, [0.0, 0.0, 1.0]), (0.37, [-0.6, 0.0, -0.8]), (0.63, [0.0, 0.0, -1.0])] {
            (c.pos, c.ahead) = ([0.5, 151.0, off], look);
            c.settle(&world, c.pos, look);
            assert!(trunk(&c), "{:?} {:?}", c.pos, c.ahead);
        }
        // On its way in and out again, at every single step.
        (c.pos, c.ahead) = ([-5.0, 151.0, 0.4], [0.8, 0.0, 0.6]);
        while c.pos[0] < 5.0 {
            let last = c.pos;
            c.pos[0] += 0.05;
            let look = normalize(add(c.ahead, [0.1, 0.0, 0.07]));
            c.ahead = look;
            c.settle(&world, last, look);
            assert!(trunk(&c), "{:?} {:?}", c.pos, c.ahead);
        }
        // In the open it looks wherever it likes.
        (c.pos, c.ahead) = ([0.5, 151.0, 9.5], [0.6, 0.0, 0.8]);
        c.settle(&world, c.pos, c.ahead);
        assert_eq!(c.ahead, [0.6, 0.0, 0.8]);
    }

    #[test]
    fn a_shoal_stays_in_water_when_it_turns() {
        let mut world = field();
        for z in -2..=2 {
            world.set_block(-1, 151, z, block::STONE);
            world.set_block(0, 151, z, block::WATER);
        }
        let mut c = Creature::shown(1, Species::Olm, [0.15, 151.0, 0.5]);
        c.ahead = [-1.0, 0.0, 0.0];
        c.make_room(&world);
        assert!(c.clear(&world, c.pos, c.ahead));
        assert_eq!(cell(c.pos), [0, 151, 0]);
    }
}
