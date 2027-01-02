//! The world and everything that happens in it by itself. The one who hosts
//! a game runs it, guests only see the result.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

#[path = "sim/beds.rs"]
pub mod beds;
#[path = "sim/works.rs"]
mod works;
#[path = "sim/finds.rs"]
mod finds;
#[path = "sim/shell.rs"]
pub mod shell;
#[path = "sim/plant.rs"]
pub mod plant;
#[path = "sim/ring.rs"]
pub mod ring;
#[path = "sim/grotto.rs"]
mod grotto;
#[path = "sim/torches.rs"]
pub mod torches;
#[path = "sim/firebox.rs"]
pub mod firebox;
#[path = "sim/steam.rs"]
pub mod steam;
#[path = "sim/traction.rs"]
mod traction;
#[path = "sim/turbines.rs"]
mod turbines;
#[path = "sim/science.rs"]
pub mod science;
#[path = "sim/pair.rs"]
pub mod pair;
#[path = "sim/volcano.rs"]
pub mod volcano;

use crate::archery::{self, Archery};
use crate::angling::{fish, Angling, News, Quarry};
use crate::block;
use crate::circuit::{Circuit, AHEAD};
use crate::world::cover::Cover;
use crate::physics::{blast, cave, gale, overhead, rail, train::Rails};
use crate::physics::craft::Refusal;
use crate::survival::Cause;
use crate::weather::Weather;
use crate::fire::{self, Air, Fire};
use crate::hearth::{self, Hearths};
use crate::plants::bees::Bees;
use crate::plants::swarm::{self, Mood};
use crate::plants::{self, Climate, Plants};
use crate::lab::{self, concrete::Casts, uses::{self, Uses}, Labs};
use crate::life::learn::{lesson::aim, Act, Word};
use crate::life::{Deed, Life, Order, Person, Species};
use crate::math::*;
use crate::physics::bodies::{Bodies, Impact};
use crate::physics::flow::Flow;
use crate::physics::{step, Cell};
use crate::world::World;

pub struct Sim {
    pub world: World,
    pub bodies: Bodies,
    pub flow: Flow,
    pub life: Life,
    pub circuit: Circuit,
    pub rails: Rails,
    traction: traction::Traction,
    torches: torches::Torches,
    /// Seconds until bad air is looked for again.
    stuffy: f32,
    pub weather: Weather,
    pub roofs: cave::Roofs,
    pub gale: gale::Gale,
    /// Whether storms do harm, the player can do without weather.
    pub rough: bool,
    pub angling: Angling,
    pub(crate) pair: pair::Pair,
    pub fire: Fire,
    pub volcanoes: volcano::Volcanoes,
    pub hearths: Hearths,
    pub archery: Archery,
    pub labs: Labs,
    pub casts: Casts,
    pub uses: Uses,
    /// Flames put out with buckets since the story looked.
    pub quenched: u16,
    /// Where wolves have eaten meat, until somebody has looked.
    pub baited: Vec<V3>,
    pub plants: Plants,
    /// Hour of the day, the host keeps it up to date.
    pub hour: f32,
    /// Places players have heard of.
    pub charts: BTreeMap<u32, Vec<crate::land::hoard::Chart>>,
    pub machines: crate::machines::Machines,
    pub reactors: plant::Reactors,
    pub boilers: steam::Boilers,
    pub rings: ring::Rings,
    pub science: science::Science,
    streets: science::Streets,
    /// Seconds until radiation harms again.
    dose: f32,
    /// Who wears a suit against it.
    pub shielded: Vec<u32>,
    /// Who wears chitin against claws and fangs.
    pub armoured: Vec<u32>,
    /// What helpers have to say with the next step.
    words: Vec<Effect>,
    /// Seconds until heat hurts again.
    scorch: f32,
}

/// Cells that falling blocks and growing trees must leave free.
fn occupied(people: &[Person]) -> impl Fn(Cell) -> bool + '_ {
    move |[x, y, z]| people.iter().any(|p| crate::survival::overlaps_player((p.pos[0], p.pos[1], p.pos[2]), 0.6, 1.8, (x, y, z)))
}

/// What somebody dies of whom this creature strikes.
fn killer(by: Species) -> Cause {
    match by {
        Species::Husk => Cause::Husk,
        Species::Wolf => Cause::Wolf,
        Species::Spider => Cause::Spider,
        Species::Snake => Cause::Snake,
        Species::Scorpion => Cause::Scorpion,
        Species::Boar => Cause::Boar,
        _ => Cause::Unknown,
    }
}

/// What a step does to players.
#[derive(Clone, Copy, Debug)]
pub enum Effect {
    Strike { person: u32, damage: f32, from: V3, cause: Cause },
    Give { person: u32, id: block::Id, count: u16 },
    /// A helper wants something from the supplies, see `Life::supply`.
    Ask { helper: u32, person: u32, id: block::Id, count: u16 },
    Word { person: u32, word: Word },
    Impact(Impact),
    /// Something went off here.
    Blast(V3),
    /// Somebody who fishes gets to know this.
    Angled { person: u32, news: News },
}

/// The cell somebody looks at from the outside, in the middle.
pub fn middle([x, y, z]: Cell) -> V3 {
    [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5]
}

/// The block a material becomes in a cell, seen from `by`.
fn placed(id: block::Id, at: Cell, by: V3) -> block::Id {
    let set = |direction| block::set_cell(block::Set { item: id, direction, second: false, open: false });
    if !(block::GATE_AND..=block::GATE_NOT).contains(&id) && set(1) == set(0) {
        return id;
    }
    let way = sub(middle(at), by);
    let ahead = aim(way);
    if set(1) != set(0) { set(ahead) } else { block::gate_cell(id, ahead, false) }
}

/// The cells something fills when it is put down. `None` if it cannot stand
/// there.
pub fn pieces(world: &World, id: block::Id, at: Cell, by: V3) -> Option<Vec<(Cell, block::Id)>> {
    let mut one = placed(id, at, by);
    let floor = |[x, y, z]: Cell| world.is_solid(x, y - 1, z);
    let mut out = Vec::new();
    match id {
        id if block::is_carried(id) => return None,
        block::DOOR => {
            let set = block::set(one)?;
            out.push((step(at, [0, 1, 0]), block::set_cell(block::Set { second: true, ..set })));
        }
        block::BED => {
            let set = block::set(one)?;
            let head = step(at, AHEAD[set.direction as usize]);
            if !floor(head) {
                return None;
            }
            out.push((head, block::set_cell(block::Set { second: true, ..set })));
        }
        block::POLE => {
            out.extend((1..MAST).map(|i| (step(at, [0, i, 0]), if i + 1 == MAST { block::POLE } else { block::SHAFT })));
            one = block::SHAFT;
        }
        block::GANTRY => {
            let (d, _) = overhead::track(world, at)?;
            return overhead::fits(world, at).then(|| overhead::mast(at, d).collect());
        }
        block::LADDER => one = wall(world, at, block::set(one)?.direction)?,
        block::WATER_WHEEL if !works::axle_rests(world, at) => return None,
        _ => {}
    }
    if (block::is_sapling(id) || block::is_flower(id)) && !plants::holds(id, world.get_block(at[0], at[1] - 1, at[2])) {
        return None;
    }
    // Small parts lie on the ground, furniture stands on it.
    if (block::is_slim(id) || matches!(id, block::DOOR | block::BED | block::CHAIR | block::POLE | block::CAMPFIRE | block::HIVE)) && !floor(at) {
        return None;
    }
    out.insert(0, (at, one));
    out.iter().all(|&([x, y, z], _)| world.can_place(x, y, z)).then_some(out)
}

/// Columns around a player whose roofs drop their snow.
const SNOWFIELD: i32 = 36;
/// Blocks a mast is high.
const MAST: i32 = 4;

/// A ladder in this cell, on the wall that is most ahead or below another.
fn wall(world: &World, at: Cell, ahead: u8) -> Option<block::Id> {
    let cell = |direction| block::set_cell(block::Set { item: block::LADDER, direction, second: false, open: false });
    let holds = |d: &u8| {
        let [x, y, z] = step(at, AHEAD[*d as usize & 3]);
        world.is_solid(x, y, z)
    };
    if let Some(d) = [0, 1, 3, 2].map(|n| (ahead + n) & 3).iter().find(|d| holds(d)) {
        return Some(cell(*d));
    }
    [1, -1].into_iter().map(|y| world.get_block(at[0], at[1] + y, at[2])).find(|id| block::item(*id) == block::LADDER)
}

/// All cells of the thing this cell belongs to.
pub fn whole(world: &World, at: Cell) -> Vec<Cell> {
    let get = |[x, y, z]: Cell| world.get_block(x, y, z);
    let id = get(at);
    let mut out = alloc::vec![at];
    if matches!(block::item(id), block::POLE | block::GANTRY) {
        let head = |id| block::is_pole(id) || block::gantry(id).is_some();
        for way in [1, -1] {
            let mut next = step(at, [0, way, 0]);
            // Another mast may stand on top of this one.
            while block::item(get(next)) == block::item(id) && !head(if way > 0 { get(step(next, [0, -1, 0])) } else { get(next) }) {
                out.push(next);
                next = step(next, [0, way, 0]);
            }
        }
        return out;
    }
    let Some(set) = block::set(id) else { return out };
    let back = if set.second { -1 } else { 1 };
    let other = match set.item {
        block::DOOR => step(at, [0, back, 0]),
        block::BED => step(at, AHEAD[set.direction as usize].map(|v| v * back)),
        _ => return out,
    };
    if block::set(get(other)).is_some_and(|o| o.item == set.item && o.direction == set.direction && o.second != set.second) {
        out.push(other);
    }
    out
}

impl Sim {
    pub fn new(mut world: World) -> Self {
        let seed = world.seed;
        // A saved circuit looks at itself once.
        let parts = world.modifications.iter().filter(|(_, id)| block::is_electric(**id));
        world.sparks = parts.map(|(&(x, y, z), _)| [x, y, z]).collect();
        let known: Vec<_> = world.sparks.iter().map(|&[x, y, z]| ([x, y, z], world.modifications[&(x, y, z)])).collect();
        known.into_iter().for_each(|part| world.note(part));
        let camps: Vec<_> = world.modifications.iter().filter(|(_, id)| block::logs(**id).is_some() || matches!(**id, block::HELM | block::TORCH_OUT | block::BOILER | block::BOILER_ON | block::GANTRY_HEAD..=block::SUBSTATION_ON)).map(|(&(x, y, z), &id)| ([x, y, z], id)).collect();
        camps.into_iter().for_each(|part| world.note(part));
        let volcanoes = volcano::Volcanoes::new(&world);
        Self { world, volcanoes, bodies: Bodies::new(seed), flow: Flow::default(), life: Life::new(seed), circuit: Circuit::default(), roofs: Default::default(), gale: gale::Gale::new(seed), rough: true, angling: Angling::new(seed), pair: Default::default(), fire: Fire::new(seed), torches: torches::Torches::new(seed), stuffy: 0.0, hearths: Hearths::new(seed), archery: Archery::default(), labs: Labs::default(), casts: Casts::default(), uses: Uses::default(), quenched: 0, baited: Vec::new(), plants: Plants::new(seed), hour: 12.0, charts: BTreeMap::new(), machines: Default::default(), reactors: Default::default(), boilers: Default::default(), rings: Default::default(), science: Default::default(), streets: Default::default(), dose: 0.0, shielded: Vec::new(), armoured: Vec::new(), words: Vec::new(), scorch: 0.0, rails: Rails::default(), traction: Default::default(), weather: Weather::new(seed) }
    }

    /// A cell got a new block or lost one: let go what has no hold any more.
    pub fn changed(&mut self, at: Cell, by: V3) {
        self.settle();
        let away = sub(middle(at), by);
        self.flow.wake(at);
        self.bodies.collapse(&mut self.world, &mut self.flow, &[at], [away[0], 0.0, away[2]]);
    }

    /// The level of the rivers and the snow on the roofs follow the weather.
    /// Hands back whom sliding snow hits.
    pub fn soak(&mut self, people: &[Person], dt: f32) -> Vec<Effect> {
        let calm = !self.rough;
        self.world.rise = if calm { 0.0 } else { self.weather.rise() };
        let mut ice = core::mem::take(&mut self.world.ice);
        ice.follow(if calm { 0.0 } else { self.weather.frost() }, self.weather.cold(), dt);
        let feet: Vec<(u32, V3)> = people.iter().map(|p| (p.id, p.pos)).collect();
        ice.bear(&self.world, &feet, dt);
        self.world.sea.follow(self.weather.season, if calm { 0.0 } else { self.weather.waves * (1.0 - ice.calms()) });
        self.world.ice = ice;
        self.bodies.moored.step(&mut self.world, dt);
        let cover = if calm { Cover::default() } else { Cover::of(self.weather.snow, self.weather.thaws()) };
        let places: Vec<[i32; 2]> = people.iter().map(|p| [floor(p.pos[0]), floor(p.pos[2])]).collect();
        let mut hit = Vec::new();
        for (at, [dx, dz]) in self.world.snow_on(cover, &places, SNOWFIELD) {
            let edge = step(at, [dx, 1, dz]);
            // It gathers at the edge and comes down there.
            let over = self.world.roof(edge[0], edge[2]).is_none();
            self.bodies.chips(block::SNOW, middle(if over { edge } else { step(at, [0, 1, 0]) }), if over { 7 } else { 2 }, 1.6);
            for p in people.iter().filter(|_| over) {
                let [x, _, z] = sub(p.pos, middle(edge));
                let below = (0.5..14.0).contains(&(edge[1] as f32 - p.pos[1]));
                let new = !hit.iter().any(|e| matches!(e, Effect::Strike { person, .. } if *person == p.id));
                if below && x * x + z * z < 1.7 && new {
                    hit.push(Effect::Strike { person: p.id, damage: 4.0, from: middle(edge), cause: Cause::Snow });
                }
            }
        }
        hit
    }

    /// The wind takes what has no hold.
    fn storm(&mut self, people: &[Person], dt: f32) {
        // Rain alone brings gusts too, but no storm.
        let wind = if self.rough && self.weather.storms() { self.weather.wind() } else { [0.0; 2] };
        let places: Vec<V3> = people.iter().map(|p| p.pos).collect();
        for sign in self.gale.step(&self.world, wind, &places, dt) {
            match sign {
                gale::Sign::Creaks(cell) => {
                    let id = self.world.get_block(cell[0], cell[1], cell[2]);
                    self.bodies.chips(id, middle(cell), 2, 0.7);
                }
                gale::Sign::Tears(cells, speed) => {
                    for &at in &cells {
                        let [x, y, z] = at;
                        let id = self.world.get_block(x, y, z);
                        if whole(&self.world, at).len() > 1 || !block::is_collectible(id) || !block::yields(id) {
                            self.take_down(at);
                            continue;
                        }
                        self.world.set_block(x, y, z, block::AIR);
                        self.bodies.chips(id, middle(at), 4, 2.0);
                        self.bodies.throw(id, middle(at), speed);
                    }
                    // What rested on it comes down as well.
                    self.settle();
                    self.bodies.collapse(&mut self.world, &mut self.flow, &cells, speed);
                }
                gale::Sign::Topples(at, away) => {
                    self.bodies.chips(block::WOOD_LOG, middle(at), 8, 2.0);
                    self.take_down(at);
                    self.changed(at, sub(middle(at), away));
                }
            }
        }
    }

    /// Roofs of mines without props.
    fn roofs_give_way(&mut self, people: &[Person], dt: f32) -> Vec<Effect> {
        let mut out = Vec::new();
        // A few in every step, a blast makes many.
        let mut few = 16;
        while few > 0 {
            let Some([x, y, z]) = self.world.undermined.pop() else { break };
            if self.world.is_solid(x, y + 1, z) {
                self.roofs.look(&self.world, [x, y, z]);
                few -= 1;
            }
        }
        for sign in self.roofs.step(&self.world, dt) {
            match sign {
                cave::Sign::Dust(cell) => {
                    let [x, y, z] = middle(cell);
                    let id = self.world.get_block(cell[0], cell[1], cell[2]);
                    self.bodies.chips(id, [x, y - 0.62, z], 3, 0.5);
                }
                cave::Sign::Falls(cells) => {
                    for p in people {
                        if let Some(cell) = cells.iter().find(|c| cave::below(**c, p.pos)) {
                            out.push(Effect::Strike { person: p.id, damage: 28.0, from: middle(*cell), cause: Cause::Roof });
                        }
                    }
                    let hit: Vec<(u32, V3)> = self.life.creatures.iter().filter_map(|c| cells.iter().find(|r| cave::below(**r, c.pos)).map(|r| (c.id, middle(*r)))).collect();
                    for (id, from) in hit {
                        out.extend(self.hit(id, 28.0, from));
                    }
                    // What was above is the roof now.
                    self.bodies.cave_in(&mut self.world, &mut self.flow, &cells);
                }
            }
        }
        out
    }

    /// Look after everything beside cells that gave way.
    fn settle(&mut self) {
        for _ in 0..64 {
            let Some(cell) = self.world.loosened.pop() else { return };
            self.unhook(cell);
            self.let_go(cell);
        }
    }

    /// Ladders without a wall and furniture without a floor come off.
    fn let_go(&mut self, at: Cell) {
        for side in crate::physics::SIDES {
            let cell = step(at, side);
            let [x, y, z] = cell;
            let id = self.world.get_block(x, y, z);
            let falls = match block::item(id) {
                block::LADDER => {
                    // A row of ladders holds as long as one of them has a wall.
                    let d = block::set(id).map_or(0, |s| s.direction);
                    let row: Vec<Cell> = [1, -1]
                        .into_iter()
                        .flat_map(|up| (0..).map(move |i| [x, y + i * up, z]).take_while(|c| self.world.get_block(c[0], c[1], c[2]) == id))
                        .collect();
                    let loose = !row.iter().any(|c| {
                        let [a, b, c] = step(*c, AHEAD[d as usize]);
                        self.world.is_solid(a, b, c)
                    });
                    if loose {
                        row.into_iter().for_each(|c| self.take_down(c));
                    }
                    false
                }
                block::WATER_WHEEL => !works::axle_rests(&self.world, cell),
                block::DOOR | block::BED if whole(&self.world, cell).len() < 2 => true,
                block::POLE | block::GANTRY => whole(&self.world, cell).len() < MAST as usize,
                block::CHAIR | block::BED | block::CAMPFIRE | block::HIVE | block::CANDLE | block::LANTERN => !self.world.is_solid(x, y - 1, z),
                // Nests hang on the trunk of a tree.
                block::NEST => ![[1, 0], [-1, 0], [0, 1], [0, -1]].iter().any(|s| self.world.get_block(x + s[0], y, z + s[1]) == block::WOOD_LOG),
                id if block::is_flower(id) => !plants::holds(id, self.world.get_block(x, y - 1, z)),
                _ => false,
            };
            if falls {
                self.take_down(cell);
            }
        }
    }

    /// Remove a thing with all its cells and leave it lying there once.
    fn take_down(&mut self, at: Cell) {
        let cells = whole(&self.world, at);
        for cell in cells {
            let [x, y, z] = cell;
            let id = self.world.get_block(x, y, z);
            self.world.set_block(x, y, z, block::AIR);
            self.bodies.drop_item(id, middle(at));
            if id == block::ASHES {
                (0..2).for_each(|_| self.bodies.drop_item(block::ASH, middle(at)));
            }
        }
    }

    /// Break a block. It jumps out as a thing to pick up.
    pub fn dig(&mut self, at: Cell, by: V3) {
        let [x, y, z] = at;
        let id = self.world.get_block(x, y, z);
        if self.world.keeps(at) && id == block::SUNFLOWER {
            // The field gives its seeds and grows again.
            self.world.set_block(x, y, z, block::SPROUT);
            (0..2).for_each(|_| self.bodies.drop_item(block::SEEDS, middle(at)));
            return;
        }
        if !block::is_breakable(id) || self.world.keeps(at) || block::item(id) == block::RAIL && self.rails.cells(&self.world).contains(&at) {
            return;
        }
        let cells = whole(&self.world, at);
        // What grows on it comes along.
        if block::is_plant(self.world.get_block(x, y + 1, z)) {
            self.dig([x, y + 1, z], by);
        }
        self.take_down(at);
        if matches!(id, block::STONE | block::LIMESTONE | block::DIRT | block::GRASS | block::SAND | block::GRAVEL
            | block::CLAY | block::COBBLESTONE | block::IRON_ORE | block::GOLD_ORE | block::COAL_ORE | block::DIAMOND_ORE | block::BASALT) {
            self.world.catch_rain(at, 0.0);
        }
        self.harvest(at, id);
        science::reveal(&mut self.world, at);
        self.bodies.chips(block::item(id), middle(at), 14, 2.4);
        for cell in cells {
            self.changed(cell, by);
        }
    }

    /// Seeds and ears besides what a block is made of.
    fn harvest(&mut self, at: Cell, id: block::Id) {
        let luck = self.life.random.unit();
        let more: &[(block::Id, u16)] = match id {
            block::SUNFLOWER => &[(block::SEEDS, 2)],
            block::LEAVES if luck < 0.14 => &[(block::SAPLING, 1)],
            block::NEEDLES if luck < 0.14 => &[(block::PINE_SAPLING, 1)],
            // Bones are ground, gypsum is burnt.
            block::BONES => &[(block::FERTILIZER, 1)],
            block::CRYSTAL => &[(block::CEMENT, 1)],
            block::GRASS if luck < 0.2 => &[(block::WHEAT, 1)],
            id if block::wheat(id) == Some(block::RIPE) => if luck < 0.5 { &[(block::WHEAT, 2), (block::HAY, 1)] } else { &[(block::WHEAT, 2)] },
            _ => &[],
        };
        if let Some(combs) = block::combs(id) {
            // Bees of a hive stay together, so the hive can be moved.
            self.plants.bees.rouse(&self.world, at);
            let swarm = block::item(id) == block::HIVE;
            self.pour_honey(at, combs);
            (0..swarm as u8).for_each(|_| self.bodies.drop_item(block::SWARM, middle(at)));
        }
        for &(id, n) in more {
            (0..n).for_each(|_| self.bodies.drop_item(id, middle(at)));
        }
    }

    /// What is in so many full combs.
    fn pour_honey(&mut self, at: Cell, combs: u8) {
        let to = add(middle(at), [0.0, 0.4, 0.0]);
        (0..combs).for_each(|_| self.bodies.drop_item(block::HONEY, to));
        (0..combs / 2).for_each(|_| self.bodies.drop_item(block::WAX, to));
    }

    /// What small insects feel now.
    pub fn mood(&self) -> Mood {
        Mood { hour: self.hour, season: self.weather.season, cold: self.weather.cold(), fall: self.weather.fall, wind: { let [x, z] = self.weather.wind(); length([x, 0.0, z]) } }
    }

    /// Swing a net: a swarm out of a home of bees, or fireflies.
    fn net(&mut self, at: Cell) -> Option<bool> {
        let above = add(middle(at), [0.0, 1.0, 0.0]);
        if block::combs(self.world.get_block(at[0], at[1], at[2])).is_some() {
            if self.plants.bees.catch(&mut self.world, at) {
                self.bodies.drop_item(block::SWARM, above);
            }
            return Some(false);
        }
        let swarm = swarm::reached(&self.world, above, swarm::Kind::Fireflies, &self.mood())?;
        if self.plants.catches(swarm.seed) {
            self.bodies.drop_item(block::GLOWWORM, above);
        }
        Some(false)
    }

    pub fn put(&mut self, at: Cell, id: block::Id, by: V3) -> bool {
        let [x, y, z] = at;
        if block::is_vehicle(id) {
            let number = self.bodies.number();
            return self.rails.place(&self.world, number, id, at, sub(middle(at), by)).is_ok();
        }
        if !self.world.can_place(x, y, z) || !block::is_collectible(id) {
            return false;
        }
        let Some(cells) = pieces(&self.world, id, at, by) else { return false };
        if id == block::RAIL {
            let busy = self.rails.cells(&self.world);
            rail::put(&mut self.world, at, sub(middle(at), by), &|c| busy.contains(&c));
        } else {
            cells.into_iter().for_each(|([x, y, z], id)| self.world.set_block(x, y, z, id));
        }
        self.changed(at, by);
        true
    }

    /// A player digs. The own helper watches.
    pub fn dig_as(&mut self, person: u32, at: Cell, by: V3) {
        let id = self.world.get_block(at[0], at[1], at[2]);
        if self.world.ice_time(at, false).is_some() {
            self.world.ice.open([at[0] as f32 + 0.5, at[2] as f32 + 0.5], 0.8);
            self.bodies.chips(block::SNOW, add(middle(at), [0.0, 0.6, 0.0]), 8, 1.8);
            return;
        }
        let house = self.house_of(at, id);
        self.dig(at, by);
        if self.world.get_block(at[0], at[1], at[2]) != id {
            self.life.saw(person, at, Act::Dug(id));
            let name = house.and_then(|site| self.life.wronged(site, at));
            self.words.extend(name.map(|name| Effect::Word { person, word: Word::Wronged(name) }));
        }
    }

    /// The village whose house a block belongs to.
    fn house_of(&self, at: Cell, id: block::Id) -> Option<Cell> {
        let [x, y, z] = at;
        let wall = matches!(id, block::WOOD_PLANKS | block::BRICK | block::GLASS | block::CLAY | block::COBBLESTONE | block::TORCH);
        if !wall || self.world.modifications.contains_key(&(x, y, z)) {
            return None;
        }
        let site = self.world.village(x, z)?.pos;
        ((x - site[0]).abs() < 28 && (z - site[2]).abs() < 28 && y > site[1]).then_some(site)
    }

    /// A player who looks towards `ahead` puts something down.
    pub fn put_as(&mut self, person: u32, at: Cell, id: block::Id, by: V3, ahead: V3) -> bool {
        let done = self.put(at, id, by);
        if done {
            let act = Act::Put { id, side: aim(sub(middle(at), by)), faces: aim(ahead) };
            self.words.extend(self.life.saw(person, at, act).map(|word| Effect::Word { person, word }));
        }
        done
    }

    pub fn step(&mut self, people: &[Person], dark: bool, dt: f32) -> Vec<Effect> {
        self.weather.step(dt, false);
        self.work_machines(people, dt);
        self.bodies.step_around(&mut self.world, &mut self.flow, dt, occupied(people));
        self.bodies.sail(&mut self.world, &mut self.flow, |id| people.iter().any(|p| p.id == id), self.weather.wind(), dt);
        self.flow.step(&mut self.world);
        if self.rough && self.weather.cold() < 0.5 {
            let rain = self.weather.fall * (1.0 - self.weather.flakes);
            self.world.collect_rain(rain, dt);
        }
        self.settle();
        let mut hits = self.run_trains(people, dt);
        self.storm(people, dt);
        hits.extend(self.soak(people, dt));
        let mut blasts = self.roofs_give_way(people, dt);
        for at in self.circuit.step(&mut self.world, dt) {
            blasts.extend(self.explode(at, people));
        }
        blasts.extend(self.split(people, dt));
        let mut out: Vec<Effect> = self.bodies.impacts.drain(..).map(Effect::Impact).collect();
        out.extend(blasts);
        out.append(&mut hits);
        self.burn(people, dt, &mut out);
        self.melt(people, dt, &mut out);
        self.shoot(people, dt, &mut out);
        self.react(people, dark, dt, &mut out);
        self.angling.quarry.clear();
        self.angling.hatch.clear();
        if !self.angling.lines.is_empty() {
            self.angling.quarry.extend(self.life.quarries().map(|c| Quarry { id: c.id, pos: c.pos, half: c.size().0, tall: c.size().1, stage: c.nature.stage }));
            let mood = self.mood();
            let floats = self.angling.lines.iter().map(|l| l.float);
            let near: Vec<V3> = floats.filter_map(|f| Some(swarm::reached(&self.world, f, swarm::Kind::Midges, &mood)?.pos)).collect();
            self.angling.hatch = near;
        }
        let anglers = self.anglers(people);
        let told = self.angling.step(&self.world, &anglers, dt);
        for (id, way) in core::mem::take(&mut self.angling.pulls) {
            self.life.pull(id, way);
        }
        let mut deeds = Vec::new();
        for (id, person, landed) in core::mem::take(&mut self.angling.beaten) {
            if landed { self.life.landed(id, person, &mut deeds) } else { self.life.tore(id, &mut deeds) }
        }
        for deed in deeds {
            self.carry_out(deed, &mut out);
        }
        for (person, news, _) in told.into_iter().filter(|t| t.0 < pair::RESTS) {
            if let News::Caught(_, weight) = news {
                out.push(Effect::Give { person, id: block::FISH, count: fish::portions(weight) as u16 });
            }
            out.push(Effect::Angled { person, news });
        }
        self.life.air = crate::life::wild::Air { wind: self.weather.wind(), rain: self.weather.fall };
        self.life.spring = self.weather.season < 1.0;
        self.life.winter = self.weather.season >= 3.0;
        self.life.village.indoors = self.weather.kind == crate::weather::Kind::Storm && self.weather.front > 0.3;
        self.life.litter = self.bodies.lying().collect();
        self.life.cars.clone_from(&self.rails.seen);
        out.append(&mut self.words);
        for deed in self.life.step(&self.world, people, dark, dt) {
            self.carry_out(deed, &mut out);
        }
        self.help_carry(dt);
        self.feed_wolves(dt);
        out
    }

    /// Reactors, the power for villages and what is learnt from all that.
    fn split(&mut self, people: &[Person], dt: f32) -> Vec<Effect> {
        let mut out = Vec::new();
        for sign in self.reactors.step(&mut self.world, dt) {
            if let plant::Sign::Melts(at) = sign {
                // The steam tears the hull open, the rest stays and glows.
                out.extend(self.explode(at, people));
                self.world.set_block(at[0], at[1], at[2], block::MELT);
            }
        }
        for (at, event) in self.rings.step(&mut self.world, &mut self.bodies, dt) {
            self.shake(at, event);
        }
        for at in self.boilers.step(&mut self.world, &mut self.bodies, dt) {
            // The plug has melted, the last steam roars out.
            self.bodies.heard.push((block::HOPPER, middle(at), 24));
            self.bodies.sprays.push((add(middle(at), [0.0, 0.6, 0.0]), 30, 3.0));
        }
        self.traction.step(&mut self.world, &mut self.rails.wire, &self.circuit, dt);
        turbines::feed(&mut self.world, [&self.reactors.given, &self.boilers.given, &self.rings.given]);
        let supplied = self.streets.step(&mut self.world, &self.circuit.served, dt);
        if !self.world.lines.cities.is_empty() || self.world.lines.ford.is_some() {
            let near: Vec<V3> = people.iter().map(|p| p.pos).collect();
            self.world.build_cities(&near, dt);
        }
        let steam = people.iter().filter_map(|p| self.rails.riding(p.id)).filter_map(|(id, _)| self.rails.seen.iter().find(|s| s.id == id)).map(|s| s.speed.abs()).fold(0.0, f32::max);
        self.science.step(&self.world, people, steam, &self.reactors, supplied, dt);
        self.dose -= dt;
        if self.dose <= 0.0 && !self.reactors.units.is_empty() {
            self.dose = 1.0;
            let harm = |pos: V3| self.reactors.rays(pos) * 5.0;
            out.extend(people.iter().map(|p| (p, harm(p.pos) * if self.shielded.contains(&p.id) { crate::survival::LEAKS } else { 1.0 })).filter(|h| h.1 > 0.05).map(|(p, damage)| Effect::Strike { person: p.id, damage, from: p.pos, cause: Cause::Rays }));
            let hurt: Vec<(u32, f32, V3)> = self.life.creatures.iter().map(|c| (c.id, harm(c.pos), c.pos)).filter(|h| h.1 > 0.2).collect();
            for (id, damage, pos) in hurt {
                out.extend(self.hit(id, damage, add(pos, [0.3, 0.0, 0.2])));
            }
        }
        out
    }

    /// What an accident of a Tokamak does to it. Nobody gets hurt.
    fn shake(&mut self, heart: Cell, event: crate::tokamak::Event) {
        use crate::tokamak::Event;
        let from = middle(heart);
        self.bodies.heard.push((block::HOPPER, from, if event == Event::Lights { 6 } else { 40 }));
        if event != Event::Cracks {
            return;
        }
        // The part that has worn the most.
        let (x, z) = ring::TUBE[self.bodies.random.next() as usize % ring::TUBE.len()];
        let at = step(heart, [x, 0, z]);
        if self.world.get_block(at[0], at[1], at[2]) == block::VESSEL {
            self.world.set_block(at[0], at[1], at[2], block::AIR);
            self.bodies.chips(block::HOPPER, middle(at), 24, 4.0);
            self.changed(at, from);
        }
    }

    /// Wolves eat the meat they stand at.
    fn feed_wolves(&mut self, dt: f32) {
        for (id, pos) in self.life.at_meat() {
            let mut ate = false;
            self.bodies.collect(pos, dt, |thing| {
                let bite = thing == block::MEAT && !ate;
                ate |= bite;
                bite
            });
            if ate {
                self.life.fed(id);
                self.baited.push(pos);
            }
        }
        let old = self.baited.len().saturating_sub(8);
        self.baited.drain(..old);
    }

    /// Helpers that gather pick up what they stand at.
    fn help_carry(&mut self, dt: f32) {
        let busy: Vec<(u32, V3)> = self.life.creatures.iter().filter(|c| c.species == Species::Helper && c.order == Order::Gather).map(|c| (c.id, c.pos)).collect();
        for (id, pos) in busy {
            let life = &mut self.life;
            self.bodies.collect(pos, dt, |thing| life.pick_up(id, thing));
        }
    }

    /// Rain and waves put torches out, neighbours light them again.
    fn drench(&mut self, dt: f32) {
        // Snow does less.
        let fall = if self.rough { self.weather.fall * (1.0 - self.weather.flakes * 0.6) } else { 0.0 };
        let creatures = &self.life.creatures;
        let people = || creatures.iter().filter(|c| c.species == Species::Villager).map(|c| c.pos).collect();
        for sign in self.torches.step(&self.world, fall, people, dt) {
            let (torches::Sign::Out([x, y, z]) | torches::Sign::Lit([x, y, z])) = sign;
            let out = matches!(sign, torches::Sign::Out(_));
            self.world.set_block(x, y, z, if out { block::TORCH_OUT } else { block::TORCH });
        }
        // Those on a craft under way.
        for i in 0..self.bodies.bodies.len() {
            let body = &self.bodies.bodies[i];
            let lit = |(_, part): &(usize, &(Cell, block::Id))| {
                let ([x, y, z], id) = **part;
                id == block::TORCH && !body.parts.iter().any(|(c, _)| c[0] == x && c[2] == z && c[1] > y)
            };
            let Some((part, _)) = body.parts.iter().enumerate().filter(|_| body.craft.is_some()).find(lit) else { continue };
            let [x, y, z] = body.place(body.parts[part].0).map(floor);
            if self.world.top(x, z) <= y && self.torches.drowns(fall, dt) {
                let id = self.bodies.number();
                let body = &mut self.bodies.bodies[i];
                body.parts[part].1 = block::TORCH_OUT;
                // Guests know it by its number and ask for the new one.
                body.id = id;
            }
        }
    }

    /// Fires of every kind, and whom they hurt.
    fn burn(&mut self, people: &[Person], dt: f32, out: &mut Vec<Effect>) {
        let air = Air { wind: self.weather.wind(), wet: self.weather.wet.max(self.weather.snow), fall: self.weather.fall };
        self.drench(dt);
        self.smother(people, dt);
        for sign in self.hearths.step(&mut self.world, air, dt) {
            match sign {
                hearth::Sign::Done(cell, id) => self.bodies.drop_item(id, add(middle(cell), [0.0, 0.5, 0.0])),
                hearth::Sign::Out(cell) => self.bodies.chips(block::COBBLESTONE, middle(cell), 4, 0.8),
                hearth::Sign::Catches(cell) => {
                    self.fire.light(&self.world, cell);
                }
            }
        }
        for sign in self.fire.step(&self.world, air, dt) {
            match sign {
                fire::Sign::Burnt(at @ [x, y, z], id) => {
                    let burnt = self.world.get_block(x, y, z);
                    self.world.set_block(x, y, z, id);
                    if matches!(block::item(burnt), block::WOOD_LOG | block::WOOD_PLANKS) {
                        self.bodies.drop_item(block::ASH, middle(at));
                    }
                    // What rested on it comes down.
                    if id == block::AIR {
                        self.changed(at, add(middle(at), [0.3, 0.0, 0.2]));
                    }
                }
                fire::Sign::Out(_) => {}
                fire::Sign::Charge(cell) => self.circuit.light(&mut self.world, cell, 0.4),
            }
        }
        self.scorch -= dt;
        if self.scorch > 0.0 || self.fire.flames.is_empty() && self.world.hearths.is_empty() {
            return;
        }
        self.scorch = 0.5;
        let camps = |pos: V3| self.world.hearths.iter().any(|c| length(sub(pos, add(middle(*c), [0.0, -0.5, 0.0]))) < 0.55);
        let heat = |pos: V3| self.fire.heat(pos).max(camps(pos) as u8 as f32 * 0.6);
        out.extend(people.iter().filter(|p| heat(p.pos) > 0.3).map(|p| Effect::Strike { person: p.id, damage: heat(p.pos) * 7.0, from: add(p.pos, [0.0, -0.5, 0.0]), cause: Cause::Fire }));
        let hurt: Vec<(u32, f32, V3)> = self.life.creatures.iter().map(|c| (c.id, heat(c.pos), c.pos)).filter(|c| c.1 > 0.3).collect();
        for (id, heat, pos) in hurt {
            out.extend(self.hit(id, heat * 7.0, add(pos, [0.4, -0.3, 0.1])));
        }
    }

    /// Flasks that boil over, acid on stone and young trees.
    fn react(&mut self, people: &[Person], dark: bool, dt: f32, out: &mut Vec<Effect>) {
        for sign in self.labs.step(&self.world, dt) {
            let (lab::Sign::Spills(at, _) | lab::Sign::Lost(at)) = sign;
            let from = add(middle(at), [0.0, 0.8, 0.0]);
            self.bodies.chips(block::GLASS, from, 6, 2.0);
            if matches!(sign, lab::Sign::Spills(_, true)) {
                out.extend(people.iter().filter(|p| length(sub(add(p.pos, [0.0, 0.8, 0.0]), from)) < 2.4).map(|p| Effect::Strike { person: p.id, damage: 14.0, from, cause: Cause::Flask }));
            }
        }
        for [x, y, z] in self.casts.step(&self.world, self.weather.cold(), dt) {
            self.world.set_block(x, y, z, block::CONCRETE);
        }
        let climate = Climate { season: self.weather.season, cold: self.weather.cold(), rain: self.weather.fall };
        let places: Vec<V3> = people.iter().map(|p| p.pos).collect();
        for plants::Sign::Withers(at) in self.plants.step(&mut self.world, climate, &places, occupied(people), dt) {
            self.take_down(at);
        }
        self.plants.bees.step(&mut self.world, climate, dark, &places, dt);
        // Bees do not get through a suit or armour.
        let bare: Vec<(u32, V3)> = people.iter().filter(|p| p.mortal && !self.shielded.contains(&p.id) && !self.armoured.contains(&p.id)).map(|p| (p.id, p.pos)).collect();
        let stings = self.plants.bees.stings(&self.world, &bare, dt);
        out.extend(stings.into_iter().map(|(person, from)| Effect::Strike { person, damage: 4.0, from, cause: Cause::Bees }));
        for uses::Sign::Eaten(at, left) in self.uses.step(&self.world, dt) {
            let [x, y, z] = at;
            let id = self.world.get_block(x, y, z);
            self.world.set_block(x, y, z, block::AIR);
            self.bodies.chips(id, middle(at), 8, 0.9);
            if let Some(id) = left {
                self.bodies.drop_item(id, middle(at));
            }
            self.changed(at, add(middle(at), [0.2, 0.0, 0.3]));
        }
    }

    /// Arrows on their way, and what they do.
    fn shoot(&mut self, people: &[Person], dt: f32, out: &mut Vec<Effect>) {
        if self.archery.arrows.is_empty() && self.archery.draws.is_empty() {
            return;
        }
        let places: Vec<(u32, V3)> = people.iter().map(|p| (p.id, p.pos)).collect();
        let (fire, hearths) = (&self.fire, &self.world.hearths);
        let lights = |p: V3| fire.heat(sub(p, [0.0, 0.8, 0.0])) > 0.35 || hearths.iter().any(|c| length(sub(p, middle(*c))) < 0.65);
        for sign in self.archery.step(&self.world, &self.life, &places, &mut self.life.random.clone(), lights, dt) {
            match sign {
                archery::Sign::Hit { creature, damage, from, pos } => {
                    self.bodies.heard.push((block::WOOL, pos, 8));
                    // No spider survives an arrow, however large it is.
                    let spider = self.life.creatures.iter().any(|c| c.id == creature && c.species == Species::Spider);
                    out.extend(self.hit(creature, if spider { 1000.0 } else { damage }, from));
                }
                archery::Sign::Lands { cell, pos, burns } => {
                    self.bodies.heard.push((block::WOOD_PLANKS, pos, 6));
                    if burns {
                        self.fire.light(&self.world, cell);
                    }
                }
                archery::Sign::Breaks(pos) => self.bodies.chips(block::WOOD_PLANKS, pos, 5, 1.6),
                archery::Sign::Found { person } => out.push(Effect::Give { person, id: block::ARROW, count: 1 }),
                archery::Sign::Falls(pos) => self.bodies.drop_item(block::ARROW, pos),
            }
        }
        self.life.random.next();
    }

    /// Fill a bucket from a cell, or empty it there.
    fn pour(&mut self, at: Cell, hand: block::Id) -> Option<bool> {
        if hand == block::BUCKET {
            return (self.world.get_block(at[0], at[1], at[2]) == block::WATER).then_some(true);
        }
        let to = middle(at);
        let out = self.fire.douse(to, fire::bucket::SPLASH);
        self.chill(at);
        self.quenched = self.quenched.saturating_add(out as u16);
        self.hearths.douse(&mut self.world, to, fire::bucket::SPLASH);
        self.bodies.chips(block::WATER, add(to, [0.0, 0.6, 0.0]), if out > 0 { 24 } else { 14 }, 2.6);
        Some(true)
    }

    /// Use what is in a hand on a cell: light it, or look after a campfire.
    /// `None` if that does nothing, else whether it is used up.
    pub fn tend(&mut self, at: Cell, hand: block::Id) -> Option<bool> {
        let [x, y, z] = at;
        if let Some(used) = self.hearths.tend(&mut self.world, at, hand) {
            return Some(used);
        }
        match hand {
            block::BUCKET | block::BUCKET_FULL => return self.pour(at, hand),
            block::FUEL_ROD => return self.reactors.load(&self.world, at).then_some(true),
            block::DROPS | block::IRON if block::item(self.world.get_block(x, y, z)) == block::HEART => return self.rings.load(&self.world, at, hand).then_some(true),
            block::ACID => return self.uses.acid(&self.world, at).then_some(true),
            block::FERTILIZER | block::GUANO => return self.plants.fertilize(&mut self.world, at).then_some(true),
            block::NET => return self.net(at),
            block::SWARM => return Bees::settle(&mut self.world, at).then_some(true),
            block::PICKAXE | block::WHEAT | block::SEEDS => return self.plants.work(&mut self.world, at, hand),
            _ => {}
        }
        if matches!(hand, block::LIGHTER | block::TORCH) && self.world.get_block(x, y, z) == block::TORCH_OUT {
            self.world.set_block(x, y, z, block::TORCH);
            return Some(false);
        }
        if matches!(hand, block::LIGHTER | block::TORCH) && self.world.get_block(x, y, z) == block::BOILER {
            return self.boilers.light(at).then_some(false);
        }
        if hand != block::LIGHTER {
            return None;
        }
        if self.world.get_block(x, y, z) == block::CHARGE {
            self.circuit.touch(&mut self.world, at);
            return Some(false);
        }
        self.fire.light(&self.world, at).then_some(false)
    }

    /// Take the wheel of what is built around a helm.
    pub fn board(&mut self, person: u32, helm: Cell, look: V3) -> Result<(), Refusal> {
        self.bodies.board(&mut self.world, &mut self.flow, person, helm, look)
    }

    /// All changes of the world, with every craft put down where it is.
    pub fn moored(&self) -> alloc::collections::BTreeMap<(i32, i32, i32), block::Id> {
        let mut all = self.world.modifications.clone();
        for body in self.bodies.bodies.iter().filter(|b| b.craft.is_some()) {
            all.extend(body.parked(&self.world).into_iter().flatten().map(|([x, y, z], id)| ((x, y, z), id)));
        }
        all
    }

    /// Move the trains. They hurt whoever stands in their way.
    fn run_trains(&mut self, people: &[Person], dt: f32) -> Vec<Effect> {
        let lost = self.rails.step(&mut self.world, |id| people.iter().any(|p| p.id == id), dt);
        for (pos, goods) in lost {
            self.bodies.chips(block::IRON_ORE, pos, 24, 4.0);
            for (id, count) in goods {
                (0..count.min(24)).for_each(|_| self.bodies.drop_item(id, pos));
            }
        }
        for pos in core::mem::take(&mut self.rails.bumps) {
            self.bodies.chips(block::IRON_ORE, add(pos, [0.0, 0.4, 0.0]), 5, 1.6);
        }
        for at in core::mem::take(&mut self.rails.laid) {
            self.bodies.heard.push((block::RAIL, at, 7));
            self.bodies.chips(block::GRAVEL, at, 3, 0.9);
        }
        let mut out: Vec<Effect> = core::mem::take(&mut self.rails.halts).into_iter().map(|(person, why)| Effect::Word { person, word: Word::Halt(why) }).collect();
        for (at, way) in self.rails.dangers() {
            let hit = |pos: V3| {
                let d = sub(pos, at);
                d[1].abs() < 1.7 && d[0] * d[0] + d[2] * d[2] < 0.7
            };
            let damage = length(way) * 4.0;
            let from = sub(at, way);
            let mut any = false;
            for p in people.iter().filter(|p| hit(p.pos) && self.rails.riding(p.id).is_none()) {
                any = true;
                out.push(Effect::Strike { person: p.id, damage, from, cause: Cause::Train });
            }
            let near: Vec<u32> = self.life.creatures.iter().filter(|c| hit(c.pos)).map(|c| c.id).collect();
            for id in near {
                any = true;
                out.extend(self.hit(id, damage, from));
            }
            if any {
                self.rails.struck(at);
            }
        }
        out
    }

    /// Craft or vehicle somebody is on, with the seat there.
    pub fn riding(&self, person: u32) -> Option<(u32, V3)> {
        self.bodies.riding(person).map(|(b, seat)| (b.id, seat)).or_else(|| self.rails.riding(person)).or_else(|| self.paired(person))
    }

    /// Where a seat is now, and the course. `None` for an unknown craft.
    pub fn seat(&self, id: u32, seat: V3) -> Option<(V3, f32)> {
        if id >= pair::RESTS {
            return self.world.lines.cove().map(|c| (c.seat((id - pair::RESTS) as usize & 1), 0.0));
        }
        let body = self.bodies.bodies.iter().find(|b| b.id == id).map(|b| (b.point(seat), b.yaw()));
        body.or_else(|| self.rails.seen.iter().find(|s| s.id == id).map(|s| (s.point(seat), s.yaw())))
    }

    pub fn leave(&mut self, person: u32) {
        self.bodies.leave(person);
        self.rails.leave(person);
        self.pair.leave(person);
    }

    pub fn steer(&mut self, person: u32, wish: [f32; 2]) {
        self.bodies.steer(person, wish);
        self.rails.steer(person, wish);
    }

    /// Fill a generator from a supply of coal. Returns what it took.
    pub fn stoke(&mut self, at: Cell, coal: u16) -> u16 {
        if block::item(self.world.get_block(at[0], at[1], at[2])) == block::BOILER {
            return self.boilers.stoke(at, coal);
        }
        self.circuit.stoke(&mut self.world, at, coal)
    }

    /// Flip a switch, open a door or a gate, or light a charge.
    pub fn touch(&mut self, at: Cell) -> bool {
        if block::combs(self.world.get_block(at[0], at[1], at[2])).is_some() {
            let full = self.plants.bees.harvest(&mut self.world, at);
            self.pour_honey(at, full.unwrap_or(0));
            return full.is_some();
        }
        if block::item(self.world.get_block(at[0], at[1], at[2])) == block::RAIL {
            return !self.rails.cells(&self.world).contains(&at) && rail::throw(&mut self.world, at);
        }
        if let Some(set) = block::set(self.world.get_block(at[0], at[1], at[2])).filter(|s| matches!(s.item, block::DOOR | block::PADDOCK)) {
            for [x, y, z] in whole(&self.world, at) {
                if let Some(half) = block::set(self.world.get_block(x, y, z)) {
                    self.world.set_block(x, y, z, block::set_cell(block::Set { open: !set.open, ..half }));
                }
            }
            return true;
        }
        self.circuit.touch(&mut self.world, at)
    }

    fn explode(&mut self, at: Cell, people: &[Person]) -> Vec<Effect> {
        let from = middle(at);
        let mut out = alloc::vec![Effect::Blast(from)];
        let (gone, lit) = blast::explode(&mut self.world, &mut self.bodies, at);
        for (i, cell) in lit.into_iter().enumerate() {
            self.circuit.light(&mut self.world, cell, 0.12 + i as f32 * 0.05);
        }
        for &cell in &gone {
            self.flow.wake(cell);
        }
        self.bodies.collapse(&mut self.world, &mut self.flow, &gone, [0.0, 0.0, 1.0]);
        let hurt = |pos: V3| 95.0 * (1.0 - length(sub(add(pos, [0.0, 0.9, 0.0]), from)) / blast::FELT);
        for p in people.iter().filter(|p| hurt(p.pos) > 0.0) {
            out.push(Effect::Strike { person: p.id, damage: hurt(p.pos), from, cause: Cause::Blast });
        }
        let near: Vec<(u32, f32)> = self.life.creatures.iter().map(|c| (c.id, hurt(c.pos))).filter(|(_, d)| *d > 0.0).collect();
        for (id, damage) in near {
            out.extend(self.hit(id, damage, from));
        }
        out
    }

    pub fn carry_out(&mut self, deed: Deed, out: &mut Vec<Effect>) {
        match deed {
            Deed::Nibble([x, y, z]) => {
                let id = self.world.get_block(x, y, z);
                if block::portions(id).is_some() {
                    self.bodies.chips(block::HAY, middle([x, y, z]), 8, 1.4);
                    self.world.set_block(x, y, z, block::nibbled(id));
                }
            }
            Deed::Latch(at, open) => {
                if block::set(self.world.get_block(at[0], at[1], at[2])).is_some_and(|s| s.open != open) {
                    self.touch(at);
                }
            }
            Deed::Strike { person, damage, from, by } => {
                let damage = damage * if self.armoured.contains(&person) { crate::survival::DENTS } else { 1.0 };
                out.push(Effect::Strike { person, damage, from, cause: killer(by) });
            }
            Deed::Give { person, id, count } => out.push(Effect::Give { person, id, count }),
            Deed::Break(at) => self.dig(at, add(middle(at), [0.8, 0.0, 0.3])),
            Deed::Place(at, id) => {
                self.put(at, id, middle(at));
            }
            Deed::Copy(part) => {
                let way = AHEAD[part.side as usize % 4].map(|v| v as f32);
                if !self.put(part.at, part.id, sub(middle(part.at), way)) {
                    self.bodies.drop_item(part.id, middle(part.at));
                }
            }
            Deed::Ask { helper, person, id, count } => out.push(Effect::Ask { helper, person, id, count }),
            Deed::Say(person, word) => out.push(Effect::Word { person, word }),
            Deed::Drop(id, pos) => self.bodies.drop_item(id, pos),
            Deed::Shed(at, size) => {
                let skin = block::SHED + size.min(2) as block::Id;
                self.bodies.heard.push((block::LEAVES, middle(at), 14));
                if self.put(at, skin, middle(at)) {
                    self.life.sheds.push((at, 0.0));
                } else {
                    self.bodies.drop_item(skin, middle(at));
                }
            }
            Deed::Crumble([x, y, z]) => {
                if block::shed(self.world.get_block(x, y, z)).is_some() {
                    self.bodies.chips(block::SAND, middle([x, y, z]), 14, 1.4);
                    self.world.set_block(x, y, z, block::AIR);
                }
            }
            Deed::Gone { pos, .. } => self.bodies.chips(block::COBBLESTONE, pos, 18, 2.6),
        }
    }

    /// Hit a creature from outside.
    pub fn hit(&mut self, id: u32, damage: f32, from: V3) -> Vec<Effect> {
        let (mut deeds, mut out) = (Vec::new(), Vec::new());
        self.life.hit(id, damage, from, &mut deeds);
        for deed in deeds {
            self.carry_out(deed, &mut out);
        }
        out
    }

    /// Somebody strikes a creature with the hand.
    pub fn slap(&mut self, id: u32, damage: f32, from: V3) -> Vec<Effect> {
        let (mut deeds, mut out) = (Vec::new(), Vec::new());
        self.life.slap(id, damage, from, &mut deeds);
        for deed in deeds {
            self.carry_out(deed, &mut out);
        }
        out
    }
}

#[cfg(test)]
#[path = "sim/shore_tests.rs"]
mod shore_tests;
