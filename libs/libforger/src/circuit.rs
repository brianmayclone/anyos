//! Electricity: batteries feed cables, switches open and close them, lamps
//! and charges use the power, gates compute with it. The state of every part
//! is its block in the world, so it is saved and sent to guests like any
//! other change. A change travels on with the next beat, which makes loops
//! of gates blink instead of hang. Every line has as much power as its
//! sources give. If its parts need more, it goes dark. Villages take what
//! is left over.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use crate::block::{self, *};
use crate::physics::{step, Cell, SIDES};
use crate::world::World;

/// Seconds between two beats.
const BEAT: f32 = 0.1;
/// Seconds until a charge under power goes off, and one lit by hand.
const SPARK: f32 = 0.35;
pub const FUSE: f32 = 3.0;
/// Cells of one cable, and cells looked at in one beat.
const LONGEST: usize = 40_000;
const WORK: usize = 48_000;
/// Cells one battery can feed. A generator feeds any line.
const BATTERY_CELLS: usize = 64;
/// Kilowatts of what feeds a line.
const BATTERY_POWER: f32 = 4.0;
const GENERATOR_POWER: f32 = 60.0;
const WHEEL_POWER: f32 = 14.0;
const GATE_POWER: f32 = 10.0;
/// What a house of a village would like to have.
const HOUSE: f32 = 12.0;
/// Seconds a generator runs on one piece of coal.
pub const BURN: f32 = 150.0;

/// Directions of a gate: its output looks north, east, south or west.
pub const AHEAD: [Cell; 4] = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]];

#[derive(Default)]
pub struct Circuit {
    wait: f32,
    pub fuses: Vec<(Cell, f32)>,
    /// What the fire of each generator still lasts.
    fires: BTreeMap<Cell, f32>,
    /// Kilowatts given and needed on the line of every source and big user.
    pub lines: BTreeMap<Cell, [f32; 2]>,
    /// Kilowatts left on the line of every substation, towns not counted, and
    /// a cell that names the line.
    pub spare: BTreeMap<Cell, (f32, Cell)>,
    /// The share of its wish every connection of a village gets.
    pub served: BTreeMap<Cell, f32>,
}

/// Kilowatts a part gives by itself, without batteries.
fn gives(world: &World, cell: Cell) -> f32 {
    match at(world, cell) {
        WATER_WHEEL if world.running.contains_key(&cell) => WHEEL_POWER,
        TURBINE => world.power.get(&cell).copied().unwrap_or(0.0),
        id if fuel(id).is_some_and(|n| n > 0) => GENERATOR_POWER,
        _ => 0.0,
    }
}

/// Kilowatts a part needs to work.
fn needs(world: &World, cell: Cell) -> f32 {
    match item(at(world, cell)) {
        LAMP => 0.1,
        BELT => 0.1,
        LIFT => 1.0,
        PUMP => 15.0,
        STILL => 20.0,
        COOLER => 60.0,
        HEATER => world.draws.get(&cell).copied().unwrap_or(0.0),
        SUBSTATION => world.traction.get(&cell).copied().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// The village a connection stands in, and the kilowatts it would like.
pub fn town(world: &World, [x, _, z]: Cell) -> Option<(Cell, f32)> {
    let site = world.village(x, z)?;
    let near = (x - site.pos[0]).pow(2) + (z - site.pos[2]).pow(2) < 40 * 40;
    near.then(|| (site.pos, crate::land::houses(&site).count() as f32 * HOUSE + world.cities.get(&site.pos).copied().unwrap_or(0.0)))
}

/// The light on a post by the ways of a village.
pub fn lantern(world: &World, cell: Cell) -> bool {
    at(world, step(cell, [0, -1, 0])) == WOOD_LOG && at(world, step(cell, [0, -2, 0])) == COBBLESTONE
}

fn street_light(world: &World, cell: Cell) -> bool {
    world.towns.iter().any(|(site, share)| *share >= crate::world::ENOUGH && (site[0] - cell[0]).abs() < 32 && (site[2] - cell[2]).abs() < 32) && lantern(world, cell)
}

/// Block of a cell, also beyond the loaded land. Parts are always changes.
pub fn at(world: &World, [x, y, z]: Cell) -> block::Id {
    match world.modifications.get(&(x, y, z)) {
        Some(&id) => id,
        None => world.get_block(x, y, z),
    }
}

fn wire(id: crate::block::Id) -> bool {
    matches!(id, CABLE | CABLE_ON | SWITCH_ON | SWITCH_LIVE | POLE | POLE_ON | SHAFT | SHAFT_ON)
}

fn gap(a: Cell, b: Cell) -> i32 {
    (0..3).map(|i| (a[i] - b[i]).pow(2)).sum()
}

/// Masts joined to this one: those in reach with no other mast between.
pub fn lines(world: &World, head: Cell) -> Vec<Cell> {
    let near = world.masts_near(head);
    let between = |to: Cell| near.iter().any(|&c| c != to && gap(c, head).max(gap(c, to)) < gap(head, to));
    near.iter().copied().filter(|&c| !between(c)).collect()
}

/// A cell that feeds `to` by itself.
fn feeds(world: &World, from: Cell, to: Cell) -> bool {
    let id = at(world, from);
    id == BATTERY || gives(world, from) > 0.0 || gate(id).is_some_and(|(_, d, on)| on && step(from, AHEAD[d as usize]) == to)
}

/// Whether a part in `cell` gets power from its neighbour `from`.
pub fn live(world: &World, from: Cell, cell: Cell) -> bool {
    matches!(at(world, from), CABLE_ON | SWITCH_LIVE | POLE_ON | SHAFT_ON) || feeds(world, from, cell)
}

/// Whether a cable in `cell` joins the part next to it.
pub fn joins(world: &World, cell: Cell, next: Cell) -> bool {
    let id = at(world, next);
    match gate(id) {
        Some((kind, d, _)) => {
            let port = |turn: u8| step(next, AHEAD[(d + turn) as usize % 4]) == cell;
            port(0) || if kind == GATE_NOT { port(2) } else { port(1) || port(3) }
        }
        None => wire(id) || matches!(item(id), BATTERY | LAMP | CHARGE | SWITCH | GENERATOR | WATER_WHEEL | BELT | LIFT | PUMP | TURBINE | STATION | COOLER | HEATER | STILL),
    }
}

/// Cables also run up and down a stair of one block.
fn stairs(cell: Cell) -> impl Iterator<Item = Cell> {
    AHEAD.into_iter().flat_map(move |[x, _, z]| [[x, 1, z], [x, -1, z]].map(|s| step(cell, s)))
}

pub fn climbs(world: &World, low: Cell, high: Cell) -> bool {
    matches!(at(world, low), CABLE | CABLE_ON)
        && matches!(at(world, high), CABLE | CABLE_ON)
        && !is_solid(at(world, step(low, [0, 1, 0])))
}

fn stair_joined(world: &World, a: Cell, b: Cell) -> bool {
    if a[1] < b[1] { climbs(world, a, b) } else { climbs(world, b, a) }
}

fn put(world: &mut World, [x, y, z]: Cell, id: crate::block::Id) {
    if at(world, [x, y, z]) != id {
        world.set_block(x, y, z, id);
    }
}

impl Circuit {
    /// Light the fuse of a charge.
    pub fn light(&mut self, world: &mut World, cell: Cell, seconds: f32) {
        if item(at(world, cell)) != CHARGE {
            return;
        }
        put(world, cell, CHARGE_LIT);
        match self.fuses.iter_mut().find(|(c, _)| *c == cell) {
            Some((_, left)) => *left = left.min(seconds),
            None => self.fuses.push((cell, seconds)),
        }
    }

    /// Flip a switch or light a charge by hand. False for other blocks.
    pub fn touch(&mut self, world: &mut World, cell: Cell) -> bool {
        match at(world, cell) {
            SWITCH => put(world, cell, SWITCH_ON),
            SWITCH_ON | SWITCH_LIVE => put(world, cell, SWITCH),
            CHARGE => self.light(world, cell, FUSE),
            _ => return false,
        }
        true
    }

    /// Move on. Returns the charges that go off.
    pub fn step(&mut self, world: &mut World, dt: f32) -> Vec<Cell> {
        for (_, left) in &mut self.fuses {
            *left -= dt;
        }
        let mut off = Vec::new();
        self.fuses.retain(|&(cell, left)| {
            let there = at(world, cell) == CHARGE_LIT;
            if there && left <= 0.0 {
                off.push(cell);
            }
            there && left > 0.0
        });
        self.burn(world, dt);
        self.wait -= dt;
        if self.wait <= 0.0 && !world.sparks.is_empty() {
            self.wait = BEAT;
            self.beat(world);
        }
        off
    }

    /// Generators eat their coal.
    fn burn(&mut self, world: &mut World, dt: f32) {
        let mut out = Vec::new();
        self.fires.retain(|c, _| world.engines.contains(c));
        for &cell in &world.engines {
            let Some(pieces) = fuel(at(world, cell)).filter(|n| *n > 0) else { continue };
            let left = self.fires.entry(cell).or_insert(BURN);
            *left -= dt;
            if *left <= 0.0 {
                *left = BURN;
                out.push((cell, fueled(pieces - 1)));
            }
        }
        for (cell, id) in out {
            put(world, cell, id);
        }
    }

    /// Put coal into a generator. Returns how much of it went in.
    pub fn stoke(&mut self, world: &mut World, cell: Cell, pieces: u16) -> u16 {
        let Some(now) = fuel(at(world, cell)) else { return 0 };
        let more = pieces.min((TANK - now) as u16);
        if more > 0 {
            put(world, cell, fueled(now + more as u8));
        }
        more
    }

    fn beat(&mut self, world: &mut World) {
        let mut open: BTreeSet<Cell> = BTreeSet::new();
        // What does not fit waits for the next beat.
        let first = world.sparks.len().min(WORK / 8);
        for cell in world.sparks.drain(..first).collect::<Vec<_>>() {
            open.insert(cell);
            open.extend(SIDES.map(|s| step(cell, s)));
            open.extend(stairs(cell));
        }
        let mut writes = Vec::new();
        let mut seen = BTreeSet::new();
        for &cell in &open {
            let id = at(world, cell);
            if wire(id) {
                if !seen.contains(&cell) && seen.len() < WORK {
                    self.cable(world, cell, &mut seen, &mut writes);
                }
            } else if let Some((kind, d, on)) = gate(id) {
                let input = |turn: u8| live(world, step(cell, AHEAD[(d + turn) as usize % 4]), cell);
                let now = match kind {
                    GATE_AND => input(1) && input(3),
                    GATE_OR => input(1) || input(3),
                    GATE_XOR => input(1) != input(3),
                    _ => !input(2),
                };
                if now != on {
                    writes.push((cell, gate_cell(kind, d, now)));
                }
            } else if matches!(id, LAMP | LAMP_ON | CHARGE) {
                let power = SIDES.iter().any(|s| live(world, step(cell, *s), cell)) || id != CHARGE && street_light(world, cell);
                if id == CHARGE && power {
                    self.light(world, cell, SPARK);
                } else if id != CHARGE && power != (id == LAMP_ON) {
                    writes.push((cell, if power { LAMP_ON } else { LAMP }));
                }
            } else if matches!(item(id), STATION | PUMP | TURBINE | GENERATOR | BATTERY | COOLER | HEATER | STILL | SUBSTATION) {
                if !SIDES.iter().any(|s| wire(at(world, step(cell, *s)))) {
                    self.lines.remove(&cell);
                    self.spare.remove(&cell);
                    self.served.remove(&cell);
                    if id == STATION_ON {
                        writes.push((cell, STATION));
                    }
                }
            } else if id == CHARGE_LIT && !self.fuses.iter().any(|(c, _)| *c == cell) {
                self.fuses.push((cell, FUSE));
            }
        }
        for (cell, id) in writes {
            put(world, cell, id);
        }
    }

    /// All cells of one cable and whether anything feeds it.
    fn cable(&mut self, world: &World, start: Cell, seen: &mut BTreeSet<Cell>, writes: &mut Vec<(Cell, crate::block::Id)>) {
        let mut cells = alloc::vec![start];
        seen.insert(start);
        let mut signal = 0.0;
        let (mut batteries, mut parts) = (BTreeSet::new(), BTreeSet::new());
        let mut i = 0;
        while i < cells.len() && cells.len() < LONGEST {
            let cell = cells[i];
            i += 1;
            for side in SIDES {
                let next = step(cell, side);
                if at(world, next) == BATTERY {
                    batteries.insert(next);
                } else if gate(at(world, next)).is_some() {
                    signal += feeds(world, next, cell) as u8 as f32 * GATE_POWER;
                } else if is_electric(at(world, next)) {
                    parts.insert(next);
                }
                if wire(at(world, next)) && seen.insert(next) {
                    cells.push(next);
                }
            }
            if is_pole(at(world, cell)) {
                for next in lines(world, cell) {
                    if seen.insert(next) {
                        cells.push(next);
                    }
                }
            }
            for next in stairs(cell) {
                if !seen.contains(&next) && stair_joined(world, cell, next) {
                    seen.insert(next);
                    cells.push(next);
                }
            }
        }
        let mut supply = signal + parts.iter().map(|c| gives(world, *c)).sum::<f32>();
        // They feed a short line alone, and help on every other one.
        if supply > 0.0 || batteries.len() * BATTERY_CELLS >= cells.len() {
            supply += batteries.len() as f32 * BATTERY_POWER;
        }
        let need: f32 = parts.iter().map(|c| needs(world, *c)).sum();
        let power = supply > 0.0 && supply >= need;
        let stations: Vec<(Cell, f32)> = parts.iter().filter(|c| item(at(world, **c)) == STATION).map(|c| (*c, town(world, *c).map_or(0.0, |t| t.1))).collect();
        let wish: f32 = stations.iter().map(|s| s.1).sum();
        let share = if power && wish > 0.0 { ((supply - need) / wish).min(1.0) } else { 0.0 };
        for (cell, wish) in stations {
            let share = if wish > 0.0 { share } else { 0.0 };
            self.served.insert(cell, share);
            writes.push((cell, if share >= crate::world::ENOUGH { STATION_ON } else { STATION }));
        }
        for &cell in parts.iter().chain(&batteries) {
            if matches!(item(at(world, cell)), STATION | PUMP | TURBINE | GENERATOR | WATER_WHEEL | BATTERY | COOLER | HEATER | STILL | SUBSTATION) {
                self.lines.insert(cell, [supply, need + wish]);
            }
            if item(at(world, cell)) == SUBSTATION {
                self.spare.insert(cell, (supply - need, start));
            }
        }
        for cell in cells {
            let id = at(world, cell);
            let now = match (item(id), power) {
                (block::POLE, true) => if is_pole(id) { POLE_ON } else { SHAFT_ON },
                (block::POLE, false) => if is_pole(id) { POLE } else { SHAFT },
                (block::CABLE, true) => CABLE_ON,
                (block::CABLE, false) => CABLE,
                (_, true) => SWITCH_LIVE,
                (_, false) => SWITCH_ON,
            };
            if now != id {
                writes.push((cell, now));
            }
        }
    }
}
