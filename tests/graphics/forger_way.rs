//! The whole way in one go: from bare hands to a burning Tokamak, only with
//! the rules of the game. Every sample, part and deed has to be reachable, and
//! the hours it takes are added up. Without a window.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/tokamak.rs"]
mod tokamak;
#[path = "../../libs/libforger/src/reactor.rs"]
mod reactor;
#[path = "../../libs/libforger/src/research.rs"]
mod research;
#[path = "../../libs/libforger/src/inventory.rs"]
mod inventory;
#[path = "../../libs/libforger/src/diving.rs"]
mod diving;
#[path = "../../libs/libforger/src/survival.rs"]
mod survival;
#[path = "../../libs/libforger/src/lab.rs"]
mod lab;
#[path = "../../libs/libforger/src/archery.rs"]
mod archery;
#[path = "../../libs/libforger/src/angling.rs"]
mod angling;
#[path = "../../libs/libforger/src/fire.rs"]
mod fire;
#[path = "../../libs/libforger/src/hearth.rs"]
mod hearth;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/circuit.rs"]
mod circuit;
#[path = "../../libs/libforger/src/life.rs"]
mod life;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/plants.rs"]
mod plants;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/machines.rs"]
mod machines;
#[path = "../../libs/libforger/src/sim.rs"]
mod sim;
#[path = "../../libs/libforger/src/weather.rs"]
mod weather;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;


use std::collections::BTreeMap;

use block::*;
use inventory::{Inventory, Recipe, RECIPES};
use lab::{Stuff, Vessel};
use life::Person;
use physics::Cell;
use research::{Deed, Missing, STUDIES};
use sim::science::{reveal, Science, HOUR};
use sim::Sim;
use tokamak::{Event, Wish};
use world::World;

#[path = "../../apps/forger/src/demo/builder.rs"]
mod builder;
#[path = "../../apps/forger/src/demo/ring_yard.rs"]
mod ring_yard;
#[path = "../../apps/forger/src/demo/plant_yard.rs"]
mod plant_yard;

const DT: f32 = 1.0 / 20.0;
const SEED: u32 = 42;
/// A tunnel here meets every ore.
const DEEP: i32 = 12;
/// Half the edge of the field the tunnels go through.
const HALF: i32 = 152;
const WALK: f32 = 4.3;
/// Blocks a second of an engine on a line with slopes and stops.
const RIDE: f32 = 10.0;

/// Dig straight tunnels through the real land and follow every ore they show.
/// What a second of it gives comes out.
fn dig(world: &mut World) -> BTreeMap<Id, f32> {
    let ores = [COAL_ORE, IRON_ORE, GOLD_ORE, DIAMOND_ORE, PITCH, GRAVEL];
    let mut found: BTreeMap<Id, f32> = BTreeMap::new();
    let mut time = 0.0;
    for z in (-HALF..=HALF).step_by(8) {
        for x in -HALF..=HALF {
            time += 1.0 / WALK;
            let mut open = vec![[x, DEEP, z], [x, DEEP + 1, z]];
            while let Some(at) = open.pop() {
                let id = world.get_block(at[0], at[1], at[2]);
                if !is_breakable(id) || id == WATER {
                    continue;
                }
                time += break_time_seconds(id, ToolKind::Pick).unwrap_or(0.5);
                *found.entry(id).or_default() += 1.0;
                world.set_block(at[0], at[1], at[2], AIR);
                reveal(world, at);
                open.extend(physics::SIDES.map(|s| physics::step(at, s)).into_iter().filter(|[x, y, z]| ores.contains(&world.get_block(*x, *y, *z))));
            }
        }
    }
    found.values_mut().for_each(|n| *n /= time);
    found
}

struct Way {
    bag: Inventory,
    science: Science,
    world: World,
    /// Pieces for a second of digging, and what is left over from it.
    rates: BTreeMap<Id, f32>,
    heap: BTreeMap<Id, f32>,
    /// Seconds by what they went into.
    hands: BTreeMap<&'static str, f32>,
    depth: u32,
}

/// What is taken from the surface, with the seconds for one.
fn surface(id: Id) -> Option<f32> {
    let dig = |more: f32| break_time_seconds(id, ToolKind::Pick).unwrap_or(0.5) + more;
    Some(match id {
        WOOD_LOG | LEAVES | GRASS | SAND => dig(0.5),
        CLAY => dig(1.5),
        // A fire has to burn down, an animal has to be found.
        ASH => 20.0,
        MEAT | HIDE | WOOL => 45.0,
        _ => return None,
    })
}

/// This land is older than the limestone in caves.
fn no_limestone(recipe: &Recipe) -> bool {
    recipe.needs.iter().all(|n| n.0 != LIMESTONE)
}

/// What goes into the flask: materials, water, flame.
type Batch = (&'static [(Id, u16)], u16, u8);

fn batch(id: Id) -> Option<Batch> {
    Some(match id {
        IRON | SULFUR => (&[(IRON_ORE, 16)], 0, 2),
        ACID => (&[(SULFUR, 6)], 7, 1),
        LYE => (&[(ASH, 8)], 9, 1),
        LIME => (&[(STONE, 16)], 0, 2),
        GOLD => (&[(GOLD_ORE, 6), (ACID, 6)], 6, 1),
        SALT => (&[(ACID, 2), (LYE, 2)], 8, 0),
        CEMENT => (&[(LIME, 8), (CLAY, 8)], 0, 2),
        FERTILIZER => (&[(ASH, 6), (ACID, 6)], 4, 0),
        SOAP => (&[(MEAT, 4), (LYE, 4)], 6, 1),
        RED_GLASS => (&[(GLASS, 8), (GOLD, 2)], 0, 2),
        GREEN_GLASS => (&[(GLASS, 8), (IRON, 2)], 0, 2),
        AMBER_GLASS => (&[(GLASS, 8), (SULFUR, 2)], 0, 2),
        _ => return None,
    })
}

impl Way {
    fn new() -> Self {
        let mut world = World::with_land(SEED, 3);
        let [x, z] = [0, 0];
        world.ensure_chunks_around(x, z, HALF / 16 + 1);
        let depth = (world.height(x, z) - DEEP) as u32;
        let rates = dig(&mut world);
        Self { bag: Inventory::new(), science: Science::default(), world, rates, heap: BTreeMap::new(), hands: BTreeMap::new(), depth }
    }

    fn spend(&mut self, what: &'static str, seconds: f32) {
        *self.hands.entry(what).or_default() += seconds;
    }

    fn mine(&mut self, id: Id) {
        while self.heap.get(&id).copied().unwrap_or(0.0) < 1.0 {
            self.spend("digging", 60.0);
            for (id, rate) in &self.rates {
                *self.heap.entry(*id).or_default() += rate * 60.0;
            }
        }
        *self.heap.get_mut(&id).unwrap() -= 1.0;
        self.bag.gain(id, 1);
    }

    /// Make or fetch until there are that many.
    fn need(&mut self, id: Id, n: u16, deep: usize) {
        assert!(deep < 30, "a circle around {}", name(id));
        while self.bag.count(id) < n {
            let known = self.science.research.known;
            if let Some(seconds) = surface(id) {
                self.bag.gain(id, 1);
                self.spend("surface", seconds);
            } else if self.rates.get(&id).is_some_and(|r| *r > 0.0) {
                self.mine(id);
            } else if let Some(b) = batch(id) {
                self.react(id, b, deep);
            } else if let Some(i) = (0..RECIPES.len()).rev().find(|&i| RECIPES[i].product == id && RECIPES[i].is_known(known) && no_limestone(&RECIPES[i])) {
                for _ in 0..40 {
                    if self.bag.can_craft(&RECIPES[i], true, known) {
                        break;
                    }
                    RECIPES[i].needs.iter().for_each(|&(id, n)| self.need(id, n, deep + 1));
                }
                assert!(self.bag.craft(i, true, known), "{}", name(id));
                self.spend("workbench", 1.0);
            } else {
                panic!("nothing gives {}", name(id));
            }
        }
    }

    /// Fill a real flask, wait and take it out.
    fn react(&mut self, id: Id, (goods, water, flame): Batch, deep: usize) {
        for _ in 0..40 {
            if goods.iter().all(|g| self.bag.count(g.0) >= g.1) {
                break;
            }
            goods.iter().for_each(|&(id, n)| self.need(id, n, deep + 1));
        }
        let mut v = Vessel::default();
        (0..water).for_each(|_| assert!(v.add(Stuff::Water)));
        for &(g, n) in goods {
            for _ in 0..n {
                assert!(self.bag.spend(g) && v.add(Stuff::of(g).unwrap()), "{}", name(g));
            }
        }
        v.burner = flame;
        let wish = Stuff::of(id).unwrap();
        let (mut last, mut calm) = (0.0, 0.0);
        while calm < 4.0 || last < 0.9 {
            assert!(!v.step(DT), "{} spills", name(id));
            self.spend("waiting for the flask", DT);
            calm = if v.amount(wish) > last + 0.0005 { 0.0 } else { calm + DT };
            last = v.amount(wish);
            assert!(calm < 200.0, "{} does not come: {v:?}", name(id));
        }
        let given = v.take();
        self.science.took(&given);
        given.into_iter().for_each(|(id, n)| self.bag.gain(id, n));
        self.spend("laboratory", 12.0);
    }

    /// Pay for everything of these numbers around a place.
    fn pay(&mut self, world: &World, [x, y, z]: Cell, half: i32) {
        let mut bill: BTreeMap<Id, u16> = BTreeMap::new();
        for (dx, dz) in (-half..=half).flat_map(|dx| (-half..=half).map(move |dz| (dx, dz))) {
            for id in (0..=9).map(|h| item(world.get_block(x + dx, y + h, z + dz))) {
                match id {
                    AIR | WATER | BEDROCK => {}
                    CONCRETE => *bill.entry(CONCRETE_WET).or_default() += 1,
                    GENERATOR => {
                        *bill.entry(GENERATOR).or_default() += 1;
                        *bill.entry(COAL_ORE).or_default() += 8;
                    }
                    _ => *bill.entry(id).or_default() += 1,
                }
            }
        }
        println!("  parts: {}", bill.iter().map(|(id, n)| format!("{n} {}", name(*id))).collect::<Vec<_>>().join(", "));
        for (id, n) in bill {
            self.need(id, n, 0);
            assert_eq!(self.bag.hand_out(id, n), n);
            self.spend("building", n as f32 * 1.2);
        }
    }

    /// The next village along the railway, as often as needed.
    fn travel(&mut self, villages: u32) {
        let first = (0..60).flat_map(|x| (-60..60).map(move |z| (x * 96, z * 96))).find_map(|(x, z)| self.world.village(x, z).filter(|v| v.station)).expect("a village with a station");
        self.need(LOCO, 1, 0);
        let mut at = first.pos;
        for i in 0.. {
            let known = self.science.visited.contains(&at);
            // The deed counts for somebody who stands there.
            self.world.ensure_chunks_around(at[0], at[2], 1);
            let there = Person { pos: [at[0] as f32 + 0.5, at[1] as f32 + 1.0, at[2] as f32 + 0.5], id: 0, ahead: [0.0, 0.0, 1.0], hand: AIR, mortal: false };
            self.science.step(&self.world, &[there], 0.0, &Default::default(), 0.0, DT);
            assert!(self.science.visited.contains(&at));
            if self.science.research.deeds[Deed::Villages as usize] >= villages {
                break;
            }
            assert!(i < 40);
            let next = self.world.lines.neighbours(at)[0];
            if !known || !self.science.visited.contains(&next) {
                self.spend("riding", (next[0] - at[0]).abs() as f32 / RIDE);
                self.science.research.add(Deed::SteamWay, (next[0] - at[0]).unsigned_abs() / 1000);
            }
            at = next;
        }
    }

    fn plant(&mut self, minutes: u32) {
        let mut s = yard(|w| plant_yard::build(w, [0, 151, 0]));
        if !self.science.research.knows(research::Topic::Safety) {
            // The first one has to do without falling rods.
            assert_eq!(s.world.get_block(-2, 154, -3), GUARD);
            s.world.set_block(-2, 154, -3, AIR);
        }
        self.pay(&s.world, [0, 151, 0], 9);
        self.need(FUEL_ROD, 4, 0);
        let core = [0, 152, 0];
        s.science = self.science.clone();
        run(&mut s, 3.0);
        for _ in 0..4 {
            assert!(self.bag.spend(FUEL_ROD) && s.reactors.load(&s.world, core));
        }
        s.reactors.rods(core, 0.0);
        let mut seconds = 0.0;
        while s.science.research.deeds[Deed::QuietMinutes as usize] < minutes {
            run(&mut s, 10.0);
            seconds += 10.0;
            assert!(seconds < minutes as f32 * 90.0, "{:?}", s.reactors.units[&core]);
        }
        let u = &s.reactors.units[&core];
        println!("  reactor after {} minutes: {} kW, fuel {}, rays {}", seconds / 60.0, u.out.power, u.core.fuel, u.out.rays);
        self.science = s.science;
        self.spend("machines run by themselves", seconds);
    }

    /// Lead power to villages. Every connection takes what its houses use.
    fn supply(&mut self, hours: u32) {
        let site = (0..60).flat_map(|x| (-60..60).map(move |z| (x * 96, z * 96))).find_map(|(x, z)| self.world.village(x, z)).unwrap();
        let houses = land::houses(&site).count() as f32;
        let village = houses * 12.0;
        let villages = 5.0;
        self.need(STATION, 5, 0);
        assert_eq!(self.bag.hand_out(STATION, 5), 5);
        self.need(POLE, 400, 0);
        assert_eq!(self.bag.hand_out(POLE, 400), 400);
        self.spend("building", 5.0 * 400.0);
        let seconds = hours as f32 * 1000.0 / (village * villages) * HOUR;
        println!("  {houses} houses take {village} kW, {hours} MWh for five villages in {} minutes", seconds / 60.0);
        self.science.research.reach(Deed::Supplied, hours);
        self.spend("machines run by themselves", seconds);
    }

    fn deed(&mut self, deed: Deed, n: u32) {
        match deed {
            Deed::Substances => {
                for id in [IRON, SULFUR, ACID, LYE, LIME, SALT, GOLD, CEMENT, FERTILIZER, SOAP, RED_GLASS, GREEN_GLASS, AMBER_GLASS] {
                    if self.science.made.count_ones() < n {
                        let more = self.bag.count(id) + 1;
                        self.need(id, more, 0);
                    }
                }
            }
            Deed::SteamWay => {
                let left = n - self.science.research.deeds[Deed::SteamWay as usize];
                self.need(LOCO, 1, 0);
                self.need(COAL_ORE, 30, 0);
                self.spend("riding", left as f32 * 1000.0 / RIDE);
                self.science.research.add(Deed::SteamWay, left);
            }
            Deed::PowerHours => {
                [(GENERATOR, 1), (LAMP, 1), (CABLE, 4), (COAL_ORE, 40)].into_iter().for_each(|(id, n)| self.need(id, n, 0));
                self.spend("machines run by themselves", (n - self.science.research.deeds[deed as usize]) as f32 * HOUR);
                self.science.research.reach(deed, n);
            }
            Deed::Depth => {
                assert!(self.depth >= n, "{}", self.depth);
                self.science.research.reach(deed, self.depth);
            }
            Deed::Villages => self.travel(n),
            Deed::QuietMinutes => self.plant(n),
            Deed::Supplied => self.supply(n),
        }
    }

    fn study(&mut self) {
        while let Some(study) = { let first = self.science.research.open().next(); first } {
            println!("{}", study.name);
            for round in 0.. {
                assert!(round < 40, "{}", study.name);
                let bag = &self.bag;
                let missing: Vec<Missing> = self.science.research.missing(study, &|id| bag.count(id)).collect();
                if missing.is_empty() {
                    break;
                }
                for m in missing {
                    match m {
                        Missing::Deed(d, _) => {
                            let n = study.deeds.iter().find(|x| x.0 == d).unwrap().1;
                            if self.science.research.deeds[d as usize] < n {
                                self.deed(d, n);
                            }
                        }
                        Missing::Sample(id, _) => {
                            let n = study.samples.iter().find(|x| x.0 == id).unwrap().1;
                            self.need(id, n, 0);
                        }
                        Missing::Topic(_) => unreachable!(),
                    }
                }
            }
            assert!(research::study(&mut self.science.research, study.topic as u8, &mut self.bag));
        }
    }
}

fn yard(build: impl Fn(&mut World)) -> Sim {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 2);
    for (x, z) in (-14..=14).flat_map(|x| (-14..=14).map(move |z| (x, z))) {
        w.set_block(x, 150, z, BEDROCK);
    }
    build(&mut w);
    Sim::new(w)
}

fn run(s: &mut Sim, seconds: f32) {
    (0..(seconds / DT) as usize).for_each(|_| {
        s.step(&[], false, DT);
    });
}

#[test]
fn from_the_first_ore_to_a_burning_ring() {
    let mut way = Way::new();
    for (id, rate) in &way.rates {
        println!("an hour of digging gives {:.0} {}", rate * 3600.0, name(*id));
    }
    // Everything the surface has to give really lies around.
    let mut land = World::with_land(SEED, 3);
    land.ensure_chunks_around(0, 0, 10);
    let mut there = std::collections::BTreeSet::new();
    for (x, z) in (-150..150).flat_map(|x| (-150..150).map(move |z| (x, z))) {
        there.extend((40..110).map(|y| item(land.get_block(x, y, z))));
    }
    for id in [WOOD_LOG, GRASS, SAND, CLAY] {
        assert!(there.contains(&id), "{} within 150 blocks", name(id));
    }
    // Bare hands, then a workbench, a pickaxe, a desk and a laboratory.
    for id in [WORKBENCH, PICKAXE, DESK, LAB] {
        way.need(id, 1, 0);
        println!("has a {}", name(id));
    }
    way.study();
    assert_eq!(way.science.research.known, research::ALL);
    println!("Tokamak");
    let mut s = yard(|w| ring_yard::build(w, [0, 151, 0]));
    way.pay(&s.world, [0, 151, 0], ring_yard::HALF);
    let seconds = light(&mut s, [0, 153, 0]);
    way.spend("machines run by themselves", seconds + 90.0);
    let mut all = 0.0;
    for (what, t) in &way.hands {
        println!("{:6.1} h {what}", t / 3600.0);
        all += t;
    }
    println!("{:6.1} h if nothing runs beside something else", all / 3600.0);
}

/// What the tasks of the campaign cost, for its plan in the documents.
#[test]
fn prices_of_work() {
    let mut way = Way::new();
    way.science.research.known = research::ALL;
    let cost = |way: &mut Way, id: Id, n: u16| {
        // Without what is left over from before.
        (way.bag, way.heap) = (Inventory::new(), BTreeMap::new());
        way.hands.clear();
        way.need(id, n, 0);
        way.hands.iter().filter(|h| *h.0 != "waiting for the flask").map(|h| h.1).sum::<f32>() / n as f32
    };
    for (id, n) in [(RAIL, 3072), (BRICK, 1000), (WOOD_PLANKS, 2000), (GLASS, 200), (CONCRETE_WET, 1000), (CABLE, 600), (POLE, 300), (IRON, 200), (GOLD, 60), (DIAMOND_ORE, 40), (PITCH, 40), (STATION, 4), (LOCO, 2), (HOPPER, 4), (TURBINE, 4), (CORE, 2), (VESSEL, 16)] {
        println!("{:7.2} s for one {}", cost(&mut way, id, n), name(id));
    }
}

/// Build it with the rules players have and see that all of it stands.
fn raise(plan: builder::Plan) -> (Sim, Cell) {
    let mut w = World::with_land(SEED, 3);
    let middle = *plan.want.iter().find(|w| matches!(*w.1, CORE | HEART)).unwrap().0;
    w.ensure_chunks_around(middle[0], middle[2], 3);
    let mut s = Sim::new(w);
    let mut b = builder::Builder::new(plan);
    let by = [middle[0] as f32, middle[1] as f32 + 30.0, middle[2] as f32];
    let mut seconds = 0.0;
    let mut stage = b.stage;
    while b.stage != builder::Stage::Done {
        b.work(&mut s, by, 6, &mut |_| true, DT);
        s.step(&[], false, DT);
        seconds += DT;
        if b.stage != stage {
            stage = b.stage;
            println!("  {stage:?} after {seconds:.0} s, {} not right", b.wrong(&s.world).len());
        }
        assert!(seconds < 4000.0, "{stage:?}");
    }
    let wrong = b.wrong(&s.world);
    println!("  used: {:?}", b.used.iter().map(|(id, n)| format!("{n} {}", name(*id))).collect::<Vec<_>>());
    assert!(wrong.is_empty(), "{} wrong, {:?}", wrong.len(), wrong.iter().take(8).map(|(c, a, b)| (step_from(middle, *c), name(*a), name(*b))).collect::<Vec<_>>());
    b.stoke(&mut s, &mut |_| true);
    (s, middle)
}

fn step_from(a: Cell, b: Cell) -> Cell {
    [b[0] - a[0], b[1] - a[1], b[2] - a[2]]
}

#[test]
fn a_reactor_can_be_built_at_a_shore() {
    let world = World::with_land(SEED, 3);
    let (mut s, core) = raise(builder::Plan::shore(&world, [0, 0], 62, plant_yard::LAKE, plant_yard::plan).expect("a shore"));
    run(&mut s, 3.0);
    (0..4).for_each(|_| assert!(s.reactors.load(&s.world, core)));
    s.reactors.rods(core, 0.0);
    run(&mut s, 120.0);
    let u = &s.reactors.units[&core];
    assert!(u.out.power > 600.0 && u.core.alarm() == reactor::Alarm::Quiet && u.plant.hull > 0.9, "{u:?}");
}

#[test]
fn a_tokamak_can_be_built_at_a_shore() {
    let world = World::with_land(SEED, 3);
    let (mut s, heart) = raise(builder::Plan::shore(&world, [0, 0], 64, ring_yard::LAKE, ring_yard::plan).expect("a shore"));
    run(&mut s, 3.0);
    light(&mut s, heart);
}

/// Cool it, fill it from its own still and light it. Seconds until it burns.
fn light(s: &mut Sim, heart: Cell) -> f32 {
    // The still fills the flasks, the coolers work meanwhile.
    let mut seconds = 0.0;
    let mut flasks = 0;
    while flasks < 4 || s.rings.units[&heart].ring.cold > 19.0 {
        run(s, 5.0);
        seconds += 5.0;
        assert!(seconds < 1200.0);
        while flasks < s.bodies.lying().filter(|l| l.0 == DROPS).count() {
            assert_eq!(s.tend(heart, DROPS), Some(true));
            flasks += 1;
        }
    }
    s.rings.ask(heart, Wish { field: 1.0, gas: 0.0, heating: 0.0 });
    run(s, 30.0);
    s.rings.ask(heart, Wish { field: 1.0, gas: 0.8, heating: 0.75 });
    while !s.rings.units[&heart].ring.lit() {
        run(s, 1.0);
        seconds += 1.0;
        assert!(seconds < 1300.0);
    }
    s.rings.ask(heart, Wish { field: 1.0, gas: 0.8, heating: 0.0 });
    run(s, 60.0);
    let u = &s.rings.units[&heart];
    assert!(u.out.power > 3000.0 && u.news.1 == Some(Event::Lights), "{u:?}");
    println!("burns after {} minutes with {} kW", seconds / 60.0, u.out.power);
    seconds
}

/// Real sizes for the plan of the campaign: lines, viaducts and houses.
#[test]
fn sizes_of_the_land() {
    let mut w = World::with_land(SEED, 3);
    let first = (0..60).flat_map(|x| (-60..60).map(move |z| (x * 96, z * 96))).find_map(|(x, z)| w.village(x, z).filter(|v| v.station)).unwrap();
    let mut at = first.pos;
    let mut sum = [0usize; 3];
    let mut far = 0;
    for _ in 0..12 {
        let next = w.lines.neighbours(at)[0];
        for x in (at[0]..next[0]).step_by(1) {
            let z = (at[2].min(next[2]) - 400..=at[2].max(next[2]) + 400).step_by(1).find(|z| w.lines.rail([x, w.lines.bed(x, *z).map_or(0, |b| b.top() + 1), *z]).is_some());
            if let Some(z) = z {
                sum[w.lines.way([x, 0, z]) as usize] += 1;
            }
        }
        far += next[0] - at[0];
        println!("{} m to the next village", next[0] - at[0]);
        at = next;
    }
    println!("twelve ways, {far} m: ground, tunnel, bridge {sum:?}");
    // Blocks of a village, and of a viaduct.
    let [x, y, z] = first.pos;
    w.ensure_chunks_around(x, z, 3);
    let mut bill: BTreeMap<Id, u32> = BTreeMap::new();
    for (dx, dz) in (-26..=26).flat_map(|a| (-26..=26).map(move |b| (a, b))) {
        for h in 1..=14 {
            let id = item(w.get_block(x + dx, y + h, z + dz));
            if ![AIR, LEAVES, NEEDLES, GRASS, DIRT].contains(&id) && !is_plant(id) {
                *bill.entry(id).or_default() += 1;
            }
        }
    }
    println!("{} houses: {}", land::houses(&first).count(), bill.iter().map(|(id, n)| format!("{n} {}", name(*id))).collect::<Vec<_>>().join(", "));
}
