//! Timed headless campaign route. The driver chooses destinations, not
//! resources. Walking uses straight lines, without pathfinding or input delay.
use crate::{
    block::*,
    campaign::{course, stage::View, Seen},
    inventory::{self, Inventory},
    land,
    life::Person,
    math::{length, sub, V3},
    physics::Cell,
    sim::Sim,
    story::{
        choices::{COAL, RAILS},
        Story, Who,
    },
    world::World,
};

struct Route {
    sim: Sim,
    bag: Inventory,
    story: Story,
    at: V3,
    ticks: u32,
    start: u32,
}

const RATE: u32 = 30;
fn spot([x, y, z]: Cell) -> V3 {
    [x as f32 + 0.5, y as f32, z as f32 + 0.5]
}
impl Route {
    fn time(&mut self, seconds: f32, to: V3) {
        let n = (seconds * RATE as f32).ceil() as u32;
        for i in (1..=n).rev() {
            for j in 0..3 {
                self.at[j] += (to[j] - self.at[j]) / i as f32;
            }
            let dt = 1.0 / RATE as f32;
            let player = Person {
                id: 0,
                pos: self.at,
                ahead: [1., 0., 0.],
                hand: AIR,
                mortal: true,
            };
            self.sim.step(&[player], false, dt);
            self.sim
                .bodies
                .collect(self.at, dt, |id| self.bag.add_block(id));
            self.ticks += 1;
        }
    }
    fn wait(&mut self, t: f32) {
        self.time(t, self.at);
    }
    fn go(&mut self, p: Cell) {
        let to = spot(p);
        self.time(length(sub(to, self.at)) / 4.3, to);
    }
    fn report(&mut self, task: u8) {
        let v = View {
            sim: &self.sim,
            who: 0,
            at: self.at,
            inventory: &self.bag,
            cab: None,
        };
        course::facts(v, Seen::default(), |f| self.story.check(f));
        assert!(self.story.is_done(task), "task {task}");
        println!(
            "task {task} {} ticks, {:.2} min total",
            self.ticks - self.start,
            self.ticks as f32 / (60 * RATE) as f32
        );
        self.start = self.ticks;
    }
    fn dig(&mut self, cell: Cell) {
        let [x, y, z] = cell;
        let id = self.sim.world.get_block(x, y, z);
        assert!(length(sub(self.at, spot(cell))) <= 4.5);
        self.wait(break_time_seconds(id, self.bag.tool()).unwrap());
        self.sim.dig_as(0, cell, self.at);
        self.wait(1.0);
    }
    fn craft(&mut self, id: Id, count: u16) {
        while self.bag.count(id) < count {
            let bench = inventory::bench_near(&self.sim.world, self.at);
            let recipe = inventory::RECIPES
                .iter()
                .position(|r| r.product == id && self.bag.can_craft(r, bench, 0))
                .unwrap_or_else(|| panic!("cannot craft {id}, bench={bench}"));
            assert!(self.bag.craft(recipe, bench, 0));
            self.wait(0.5);
        }
    }
    fn place(&mut self, id: Id, at: Cell) {
        assert!(length(sub(self.at, spot(at))) <= 4.5);
        assert!(self.bag.count(id) > 0);
        assert!(self.sim.put(at, id, self.at), "place {id} at {at:?}");
        assert!(self.bag.spend(id));
        self.wait(0.5);
    }
    fn gather(&mut self, source: Id, product: Id, need: u16) {
        let [a, h, b] = self.sim.world.lines.home().unwrap();
        let mut options = vec![];
        for x in a - 60..=a + 60 {
            for z in b - 60..=b + 60 {
                let w = &self.sim.world;
                if !w.is_loaded(x, z) {
                    continue;
                }
                let y = w.height(x, z);
                for at in y - 1..=y + 7 {
                    if w.get_block(x, at, z) == source {
                        options.push([x, at, z]);
                    }
                }
            }
        }
        while self.bag.count(product) < need {
            let Some((i, _)) = options
                .iter()
                .enumerate()
                .min_by_key(|(_, p)| (100. * length(sub(spot(**p), self.at))) as i32)
            else {
                panic!(
                    "only {} of {product}, wanted {need} near {h}",
                    self.bag.count(product)
                );
            };
            let [x, y, z] = options.swap_remove(i);
            if self.sim.world.get_block(x, y, z) != source {
                continue;
            }
            self.go([x, y + 1, z]);
            self.dig([x, y, z]);
            self.go([x, y, z]);
            self.wait(0.65);
        }
    }
    fn give(&mut self, who: Who, id: Id, amount: u16) {
        let find = |sim: &Sim| {
            sim.life
                .creatures
                .iter()
                .find(|c| {
                    c.species == crate::life::Species::Villager
                        && crate::life::village::NAMES.get(c.master as u8 as usize)
                            == Some(&who.name())
                })
                .map(|c| c.pos)
        };
        for _ in 0..6 {
            let there = find(&self.sim).expect("villager nearby");
            let distance = length(sub(there, self.at));
            if distance < 3.0 {
                break;
            }
            self.time(distance / 4.3, there);
        }
        assert!(length(sub(find(&self.sim).unwrap(), self.at)) < 3.0);
        assert_eq!(
            self.story
                .hand(who, |i| if id == i { self.bag.count(i) } else { 0 }),
            Ok((id, amount))
        );
        assert_eq!(self.bag.hand_out(id, amount), amount);
        self.wait(1.);
    }
}

#[test]
fn the_first_winter() {
    let of = land::for_story(42);
    let mut world = World::with_land(of.seed, of.land);
    let [x, y, z] = world.lines.home().unwrap();
    let [a, _, b] = world.lines.coal().unwrap();
    world.ensure_chunks_around(x, z, 3);
    let (u, v, w) = world.spawn();
    let mut r = Route {
        sim: Sim::new(world),
        story: Story::default(),
        bag: Inventory::new(),
        at: [u, v, w],
        ticks: 0,
        start: 0,
    };
    println!("seed {} home {x} {y} {z}", of.seed);
    r.gather(WOOD_LOG, WOOD_LOG, 8);
    r.craft(WOOD_PLANKS, 16);
    r.craft(WORKBENCH, 1);
    r.craft(TORCH, 5);
    let camp = [x - 6, y, z + 2];
    r.go(camp);
    r.place(WORKBENCH, [x - 5, y, z + 2]);
    for dx in [-7, -8] {
        r.place(TORCH, [x + dx, y, z + 2]);
    }
    r.report(0);
    for dx in -5..=5i32 {
        if r.bag.count(IRON_ORE) >= 3 && r.bag.count(PICKAXE) == 0 {
            r.go(camp);
            r.craft(PICKAXE, 1);
            assert!(r.bag.bind(PICKAXE));
        }
        for dz in 0..=4 {
            let (i, j) = (a + dx, b + dz + (dx.abs() + 1) / 3);
            let top = r.sim.world.height(i, j);
            r.go([i, top + 1, j]);
            for depth in 0..=4 {
                let cell = [i, top - depth, j];
                r.dig(cell);
                r.go(cell);
                r.wait(0.65);
            }
        }
    }
    r.go(camp);
    println!(
        "ore {} coal {}",
        r.bag.count(IRON_ORE),
        r.bag.count(COAL_ORE)
    );
    r.give(Who::Jorin, IRON_ORE, 12);
    r.give(Who::Jorin, COAL_ORE, 16);
    r.report(1);
    r.gather(WOOD_LOG, WOOD_LOG, 74);
    r.gather(GRASS, WHEAT, 16);
    r.gather(COBBLESTONE, COBBLESTONE, 3);
    r.go(camp);
    r.craft(CAMPFIRE, 1);
    let fire = [x - 6, y, z + 1];
    r.place(STONE, [x - 6, y + 3, z + 1]);
    r.place(CAMPFIRE, fire);
    assert_eq!(r.sim.tend(fire, TORCH), Some(false));
    for n in 0..16 {
        if r.bag.count(BREAD) >= 12 {
            break;
        }
        assert!(r.bag.spend(WHEAT));
        assert_eq!(
            r.sim.tend(fire, WHEAT),
            Some(true),
            "loaf {n} fire {:?}",
            logs(r.sim.world.get_block(fire[0], fire[1], fire[2]))
        );
        r.wait(16.);
        r.go([fire[0] + 1, fire[1], fire[2]]);
        r.wait(0.7);
        r.go(camp);
    }
    r.give(Who::Mara, WOOD_LOG, 64);
    r.give(Who::Mara, BREAD, 12);
    r.report(2);
    r.craft(WOOD_PLANKS, 14);
    r.craft(LADDER, 28);
    let i = x + 18;
    let j = z + 3;
    let top = r.sim.world.height(i, j);
    r.go([i, top + 1, j]);
    for d in 0..=25 {
        let cell = [i, top - d, j];
        r.dig(cell);
        r.go(cell);
        r.place(LADDER, cell);
    }
    for dx in [-1, 1] {
        let cell = [i + dx, top - 25, j];
        r.dig(cell);
        r.place(TORCH, cell);
    }
    r.report(3);
    r.go(camp);
    r.give(Who::Mara, COAL_ORE, 40);
    assert!(r.story.decide(COAL, 1));
    r.report(4);
    r.gather(SAND, SAND, 36);
    r.go(camp);
    r.craft(BRICK, 48);
    r.craft(GLASS, 12);
    r.give(Who::Mara, BRICK, 48);
    r.give(Who::Mara, GLASS, 12);
    r.report(6);
    assert_eq!(r.story.chapter(), 2);
    // Follow the stops east and return for the timber order. Follow the
    // terrain height in short legs. This is a timing model, not navigation AI.
    for stop in [1, 2, 1, 0] {
        let [end, _, south] = r.sim.world.lines.village(stop).unwrap();
        let [start, _, north] = r.at.map(|v| v.floor() as i32);
        let steps = ((end - start).abs() / 16).max(1);
        for k in 1..=steps {
            let i = start + (end - start) * k / steps;
            let j = north + (south - north) * k / steps;
            r.sim.world.stream_around(&[(i, j, 1)], 9, |_, _| {});
            r.go([i, r.sim.world.height(i, j) + 1, j]);
        }
        if stop == 2 {
            r.report(7);
            assert!(r.story.decide(RAILS, 0));
            r.report(8);
        }
    }
    r.sim.world.ensure_chunks_around(x, z, 4);
    r.gather(WOOD_LOG, WOOD_LOG, 96);
    r.craft(WOOD_PLANKS, 384);
    r.go(camp);
    r.give(Who::Mara, WOOD_PLANKS, 384);
    r.report(9);
}
