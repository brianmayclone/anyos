//! What makes a house somebody can live in: a closed room with a door, a
//! bed and light. Rules only.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use crate::block::{self, BED, DOOR, LAMP};
use crate::physics::{step, Cell, SIDES};
use crate::world::World;

/// Free cells of a room, at least and at most.
const ROOM: core::ops::RangeInclusive<usize> = 16..=400;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Room {
    /// The lower half of the door. A door belongs to one home.
    pub door: Cell,
    /// Free cell in front of the door, and one to stand on inside.
    pub step: Cell,
    pub floor: Cell,
}

/// What a bed lacks to be a home.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lack {
    /// Open to the sky or to the side, or far too big.
    Walls,
    Space,
    Door,
    Light,
}

fn get(world: &World, [x, y, z]: Cell) -> block::Id {
    world.get_block(x, y, z)
}

/// A closed room: the cells one can be in, what stands around them, the
/// lower halves of its doors and whether there is light.
pub struct Space {
    pub free: BTreeSet<Cell>,
    pub rim: BTreeSet<Cell>,
    pub doors: BTreeSet<Cell>,
    pub light: bool,
}

/// Look around in a room, from something that stands in it.
pub fn explore(world: &World, start: Cell, most: usize) -> Result<Space, Lack> {
    let mut cells = alloc::vec![start];
    let mut room = Space { free: [start].into(), rim: BTreeSet::new(), doors: BTreeSet::new(), light: false };
    let mut i = 0;
    while i < cells.len() {
        for s in SIDES {
            let next = step(cells[i], s);
            let id = get(world, next);
            // A door ends the room, open or not.
            if block::item(id) == DOOR {
                let below = step(next, [0, -1, 0]);
                room.doors.insert(if block::item(get(world, below)) == DOOR { below } else { next });
            } else if block::item(id) == LAMP {
                room.light = true;
            } else if block::is_solid(id) {
                room.rim.insert(next);
            } else if room.free.insert(next) {
                room.light |= block::is_light_source(id);
                cells.push(next);
            }
        }
        if cells.len() > most {
            return Err(Lack::Walls);
        }
        i += 1;
    }
    Ok(room)
}

/// Look around in the room a bed stands in.
pub fn room(world: &World, bed: Cell) -> Result<Room, Lack> {
    let Space { free: cells, doors, light, .. } = explore(world, bed, *ROOM.end())?;
    if cells.len() < *ROOM.start() {
        return Err(Lack::Space);
    }
    let stands = |c: Cell| get(world, c) == block::AIR && get(world, step(c, [0, 1, 0])) == block::AIR && block::is_solid(get(world, step(c, [0, -1, 0])));
    let way = doors.iter().find_map(|&door| {
        // From one side to the other.
        SIDES[2..].iter().find(|s| cells.contains(&step(door, **s))).map(|s| (door, step(door, s.map(|v| -v))))
    });
    let (door, step_out) = way.filter(|w| stands(w.1)).ok_or(Lack::Door)?;
    if !light {
        return Err(Lack::Light);
    }
    let far = |c: &Cell| (c[0] - door[0]).abs() + (c[2] - door[2]).abs();
    let floor = cells.iter().copied().filter(|c| stands(*c)).max_by_key(far).ok_or(Lack::Space)?;
    Ok(Room { door, step: step_out, floor })
}

/// All homes people have built around a place, each door once, without the
/// one whose bed is `own`. Beds that lack something come second.
pub fn around(world: &World, [x, y, z]: Cell, reach: i32, own: Option<Cell>) -> (Vec<Room>, Vec<(Cell, Lack)>) {
    let beds = world.modifications.range((x - reach, 0, i32::MIN)..=(x + reach, i32::MAX, i32::MAX));
    let beds = beds.filter(|(c, id)| (c.2 - z).abs() <= reach && (c.1 - y).abs() <= 24 && block::set(**id).is_some_and(|s| s.item == BED && !s.second));
    let (mut homes, mut lacks) = (Vec::<Room>::new(), Vec::new());
    for (&(bx, by, bz), _) in beds {
        let bed = [bx, by, bz];
        if own.is_some_and(|o| (0..3).all(|i| (o[i] - bed[i]).abs() <= 1)) {
            continue;
        }
        match room(world, bed) {
            Ok(r) if homes.iter().all(|h| h.door != r.door) => homes.push(r),
            Ok(_) => {}
            Err(lack) => lacks.push((bed, lack)),
        }
    }
    (homes, lacks)
}
