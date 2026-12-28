//! Statics of blocks. Natural ground always holds. Everything else has to
//! stand on something or reach out no further than its material allows.

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec::Vec;

use super::{step, Cell, SIDES};
use crate::block;
use crate::world::World;

/// Larger buildings count as stable, so a change never stalls the game.
const LIMIT: usize = 4096;
/// Steps from a log within which leaves belong to its tree.
const CROWN: u8 = 5;

pub type Group = Vec<(Cell, block::Id)>;

/// Blocks a material reaches sideways from its support.
pub(super) fn strength(id: block::Id) -> u8 {
    match block::item(id) {
        block::WOOD_LOG | block::WOOD_PLANKS | block::WORKBENCH | block::HELM | block::WHEEL | block::TABLE | block::SHELF | block::DOOR => 8,
        block::STONE | block::LIMESTONE | block::FLOWSTONE | block::SANDSTONE | block::COBBLESTONE | block::BRICK | block::BASALT | block::OBSIDIAN => 6,
        block::IRON_ORE | block::GOLD_ORE | block::DIAMOND_ORE | block::COAL_ORE => 7,
        block::CONCRETE => 10,
        id if block::is_glass(id) => 3,
        block::SAND | block::GRAVEL | block::CONCRETE_WET => 0,
        _ => 2,
    }
}

pub(super) fn at(world: &World, [x, y, z]: Cell) -> block::Id {
    world.get_block(x, y, z)
}

/// Whether a block carries others. Leaves only hang on trees.
pub(super) fn bears(id: block::Id) -> bool {
    block::is_solid(id) && !block::is_leaves(id)
}

/// Ground as the world was made, and bedrock. It never falls.
pub(super) fn natural(world: &World, cell: Cell) -> bool {
    let [x, y, z] = cell;
    at(world, cell) == block::BEDROCK
        || !world.modifications.contains_key(&(x, y, z)) && y <= world.height(x, z)
}

/// Sand and the like slides at once when nothing is below.
pub fn granular(id: block::Id) -> bool {
    matches!(id, block::SAND | block::GRAVEL | block::CONCRETE_WET)
}

/// Groups of blocks without hold around the changed cells. The world stays
/// as it is, the caller takes the blocks out.
pub fn falling(world: &World, changed: &[Cell]) -> Vec<Group> {
    let mut seen = BTreeSet::new();
    let mut groups = Vec::new();
    for &cell in changed {
        pour(world, cell, &mut seen, &mut groups);
    }
    for start in changed.iter().flat_map(|&c| SIDES.map(|side| step(c, side)).into_iter().chain([c])) {
        if seen.contains(&start) || !bears(at(world, start)) || natural(world, start) {
            continue;
        }
        let Some(mut parts) = connected(world, start) else { continue };
        parts.retain(|cell| seen.insert(*cell));
        // A moored raft lies on the water.
        if parts.len() <= super::craft::LARGEST {
            let list: Group = parts.iter().map(|&c| (c, at(world, c))).collect();
            if super::craft::afloat(world, &list) {
                continue;
            }
        }
        groups.extend(split(world, unsupported(world, &parts, |c| strength(at(world, c)))));
    }
    groups
}

/// A column of sand above an empty cell, also of the ground itself, and a
/// torch that stood on it.
fn pour(world: &World, cell: Cell, seen: &mut BTreeSet<Cell>, groups: &mut Vec<Group>) {
    let mut next = cell;
    if !granular(at(world, cell)) || bears(at(world, step(cell, SIDES[0]))) {
        if bears(at(world, cell)) {
            return;
        }
        next = step(cell, SIDES[1]);
    }
    let mut group = Group::new();
    while granular(at(world, next)) && seen.insert(next) {
        group.push((next, at(world, next)));
        next = step(next, SIDES[1]);
    }
    if block::is_slim(at(world, next)) && seen.insert(next) {
        group.push((next, at(world, next)));
    }
    if !group.is_empty() {
        groups.push(group);
    }
}

/// All bearing blocks joined to `start` that are not natural ground.
pub(super) fn connected(world: &World, start: Cell) -> Option<BTreeSet<Cell>> {
    let mut parts = BTreeSet::from([start]);
    let mut open = alloc::vec![start];
    while let Some(cell) = open.pop() {
        for side in SIDES {
            let next = step(cell, side);
            if !parts.contains(&next) && bears(at(world, next)) && !natural(world, next) {
                parts.insert(next);
                open.push(next);
            }
        }
        if parts.len() > LIMIT {
            return None;
        }
    }
    Some(parts)
}

/// Spread the hold from the ground: straight up for free, sideways and
/// downwards at the cost of one step. `reaches` is how far a cell may be from
/// its support to hang there on its own.
pub(super) fn unsupported(world: &World, parts: &BTreeSet<Cell>, reaches: impl Fn(Cell) -> u8) -> BTreeSet<Cell> {
    let mut reach: BTreeMap<Cell, u8> = BTreeMap::new();
    let mut open = VecDeque::new();
    for &cell in parts {
        let id = at(world, cell);
        for (i, side) in SIDES.into_iter().enumerate() {
            let next = step(cell, side);
            // A trunk stands on the ground, a slope beside it is no hold.
            // Behind the edge of the loaded land it goes on, with a pillar
            // that nobody can see yet.
            let holds = !world.known(next[0], next[2]) || bears(at(world, next)) && natural(world, next) && (i == 0 || id != block::WOOD_LOG);
            if holds {
                let cost = (i != 0) as u8;
                if reach.get(&cell).is_none_or(|&old| cost < old) {
                    reach.insert(cell, cost);
                }
            }
        }
        match reach.get(&cell) {
            Some(0) => open.push_front(cell),
            Some(_) => open.push_back(cell),
            None => {}
        }
    }
    while let Some(cell) = open.pop_front() {
        let have = reach[&cell];
        for (i, side) in SIDES.into_iter().enumerate() {
            let next = step(cell, side);
            if !parts.contains(&next) {
                continue;
            }
            let cost = have.saturating_add((i != 1) as u8);
            // What stands on something that holds is carried, whatever it is.
            if (i == 1 || cost <= reaches(next)) && reach.get(&next).is_none_or(|&old| cost < old) {
                reach.insert(next, cost);
                if i == 1 { open.push_front(next) } else { open.push_back(next) }
            }
        }
    }
    parts.iter().copied().filter(|cell| !reach.contains_key(cell)).collect()
}

/// Separate what is not joined and give trees their leaves and torches.
fn split(world: &World, mut loose: BTreeSet<Cell>) -> Vec<Group> {
    let mut groups = Vec::new();
    while let Some(&start) = loose.first() {
        loose.remove(&start);
        let mut cells = alloc::vec![start];
        let mut i = 0;
        while i < cells.len() {
            for side in SIDES {
                let next = step(cells[i], side);
                if loose.remove(&next) {
                    cells.push(next);
                }
            }
            i += 1;
        }
        let mut group: Group = cells.iter().map(|&c| (c, at(world, c))).collect();
        crown(world, &mut group);
        for &cell in &cells {
            let above = step(cell, SIDES[1]);
            if block::is_slim(at(world, above)) {
                group.push((above, at(world, above)));
            }
        }
        groups.push(group);
    }
    groups
}

fn crown(world: &World, group: &mut Group) {
    let own: BTreeSet<Cell> = group.iter().filter(|(_, id)| *id == block::WOOD_LOG).map(|(c, _)| *c).collect();
    let mut open: VecDeque<(Cell, u8)> = own.iter().map(|&c| (c, 0)).collect();
    let mut seen = BTreeSet::new();
    while let Some((cell, far)) = open.pop_front() {
        if far == CROWN {
            continue;
        }
        for side in SIDES {
            let next = step(cell, side);
            let leaf = at(world, next);
            if block::is_leaves(leaf) && !other_trunk(world, next, &own) && seen.insert(next) {
                group.push((next, leaf));
                open.push_back((next, far + 1));
            }
        }
    }
}

/// Whether leaves hang closer to a tree that stays.
fn other_trunk(world: &World, [x, y, z]: Cell, own: &BTreeSet<Cell>) -> bool {
    (-1..=1).any(|dz| {
        (-1..=1).any(|dx| {
            (-2..=1).any(|dy| {
                let cell = [x + dx, y + dy, z + dz];
                at(world, cell) == block::WOOD_LOG && !own.contains(&cell)
            })
        })
    })
}
