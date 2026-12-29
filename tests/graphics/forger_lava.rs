//! Lava that flows, cools and burns, and eruptions of volcanoes.
//! Run: sh tests/graphics/forger_host.sh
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

use block::*;
use land::volcano::{self, Volcano, FOOT, WIDE};
use land::Origin;
use life::Person;
use physics::{lava, Cell};
use sim::volcano::{awake, Awake, Stage, CALMS, RUMBLES, SPITS};
use sim::{Effect, Sim};
use world::World;

const DT: f32 = 1.0 / 30.0;
const Y: i32 = 151;

/// A floor of stone in the sky, with land that has nothing to do with it.
fn floor() -> Sim {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 3);
    let mut s = Sim::new(w);
    s.rough = false;
    for (x, z) in (-24..=24).flat_map(|x| (-24..=24).map(move |z| (x, z))) {
        for y in Y - 6..Y {
            s.world.set_block(x, y, z, STONE);
        }
    }
    s
}

/// A basin whose lava counts as made with the land.
fn basin(s: &mut Sim) {
    for (x, z) in (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))) {
        s.world.set_block(x, Y - 1, z, LAVA);
        s.world.modifications.remove(&(x, Y - 1, z));
    }
    run(s, 4.0);
}

fn run(s: &mut Sim, seconds: f32) -> Vec<Effect> {
    with(s, &[], seconds)
}

fn with(s: &mut Sim, people: &[Person], seconds: f32) -> Vec<Effect> {
    (0..(seconds / DT) as usize).flat_map(|_| s.step(people, false, DT)).collect()
}

fn person(pos: math::V3) -> Person {
    Person { id: 0, pos, ahead: [0.0, 0.0, 1.0], hand: AIR, mortal: true }
}

fn count(s: &Sim, id: Id) -> usize {
    // Lumps that fell back into the crater belong to its lake.
    let lake = |c: Cell| s.world.lines.volcano(c[0], c[2]).is_some_and(|v| v.holds(c) && c[1] <= v.rests());
    s.world.modifications.iter().filter(|(c, v)| **v == id && !lake([c.0, c.1, c.2])).count()
}

#[test]
fn a_lake_stays_as_it_is_until_somebody_opens_it() {
    let mut s = floor();
    basin(&mut s);
    run(&mut s, 90.0);
    assert_eq!((count(&s, LAVA), count(&s, BASALT), s.volcanoes.flowing()), (0, 0, 0));
    // A trench down from the edge.
    for x in 4..=9 {
        for y in (Y - 1 - (x - 4)).max(Y - 5)..Y {
            s.world.set_block(x, y, 0, AIR);
        }
    }
    run(&mut s, 8.0);
    assert!(s.world.get_block(9, Y - 5, 0) == LAVA, "it runs down the trench");
    assert!(s.volcanoes.flowing() < 60);
    run(&mut s, 160.0);
    assert_eq!(count(&s, LAVA), 0, "all that flowed is stone");
    assert!(count(&s, BASALT) >= 6);
    assert_eq!(s.world.get_block(0, Y - 1, 0), LAVA, "the lake has not lost anything");
}

fn spread(s: &Sim) -> Option<i32> {
    s.world.modifications.iter().filter(|(_, id)| matches!(**id, LAVA | BASALT)).map(|((x, _, z), _)| x.abs() + z.abs()).max()
}

#[test]
fn it_creeps_only_a_few_blocks_over_level_ground() {
    let mut s = floor();
    s.world.set_block(0, Y, 0, LAVA);
    s.world.modifications.remove(&(0, Y, 0));
    run(&mut s, 25.0);
    assert_eq!(spread(&s), Some(lava::REACH as i32));
}

#[test]
fn a_stream_loses_its_extra_reach_when_the_eruption_ends() {
    let mut s = floor();
    let mut lava = lava::Lava::new(s.world.seed);
    let mut v = Volcano { pos: [0, 0, 0], way: [1.0, 0.0], seed: 164 };
    v.pos[1] = Y + 1 - v.brim();
    // Let the lava fall into a closed well, then open it after the eruption.
    for &[x, _, z] in &physics::SIDES[2..] {
        s.world.set_block(x, Y, z, STONE);
    }
    s.world.set_block(0, Y + 1, 0, LAVA);
    s.world.modifications.remove(&(0, Y + 1, 0));
    lava.step(&mut s.world, &[v], 0.0, DT);
    assert_eq!(s.world.get_block(0, Y, 0), LAVA);
    s.world.set_block(1, Y, 0, AIR);
    for _ in 0..(10.0 / DT) as usize {
        lava.step(&mut s.world, &[], 0.0, DT);
    }
    assert_eq!(spread(&s), Some(lava::REACH as i32));
}

#[test]
fn a_fed_column_spills_onto_a_ledge_but_not_into_thin_air() {
    let mut s = floor();
    let mut lava = lava::Lava::new(s.world.seed);
    let v = Volcano { pos: [30, Y - 20, 0], way: [-1.0, 0.0], seed: 164 };
    // Two flowing blocks on the slope, outside the natural crater.
    s.world.set_block(0, Y, 0, LAVA);
    s.world.set_block(0, Y + 1, 0, LAVA);
    s.world.set_block(1, Y, 0, STONE);
    s.world.set_block(1, Y + 1, 0, STONE);
    let mut advance = |w: &mut World| {
        for _ in 0..(2.0 / DT) as usize {
            lava.step(w, &[v], 0.0, DT);
        }
    };
    advance(&mut s.world);
    assert_eq!(s.world.get_block(-1, Y + 1, 0), AIR);
    s.world.set_block(1, Y + 1, 0, AIR);
    advance(&mut s.world);
    assert_eq!(s.world.get_block(1, Y + 1, 0), LAVA);
    assert_eq!(s.world.get_block(-1, Y + 1, 0), AIR);
}

#[test]
fn water_makes_glass_of_a_lake_and_basalt_of_a_stream() {
    let mut s = floor();
    basin(&mut s);
    s.world.set_block(0, Y, 0, WATER);
    run(&mut s, 2.0);
    assert_eq!(s.world.get_block(0, Y - 1, 0), OBSIDIAN);
    s.world.set_block(12, Y, 12, LAVA);
    run(&mut s, 1.0);
    s.world.set_block(13, Y, 12, WATER);
    run(&mut s, 2.0);
    assert_eq!(s.world.get_block(12, Y, 12), BASALT);
}

#[test]
fn a_bucket_of_water_makes_a_way_over_it() {
    let mut s = floor();
    basin(&mut s);
    let at = fire::bucket::lands(&s.world, [0.5, Y as f32 + 1.6, 4.5], math::normalize([0.0, -0.5, -1.0]));
    assert_eq!(s.world.get_block(at[0], at[1], at[2]), LAVA, "it lands on the lava, not below it");
    assert_eq!(fire::bucket::scoops(&s.world, [0.5, Y as f32 + 1.6, 0.5], [0.0, -1.0, 0.0]), None, "no bucket takes lava");
    assert_eq!(s.tend(at, BUCKET_FULL), Some(true));
    assert!(count(&s, OBSIDIAN) >= 4);
    assert!(s.put([0, Y - 1, 0], STONE, [0.5, Y as f32 + 1.0, 4.0]), "blocks can be put into it");
}

#[test]
fn it_burns_people_things_and_wood() {
    let mut s = floor();
    basin(&mut s);
    let sum = |all: Vec<Effect>| all.iter().map(|e| if let Effect::Strike { damage, .. } = e { *damage } else { 0.0 }).sum::<f32>();
    let within = sum(with(&mut s, &[person([0.5, Y as f32 - 0.6, 0.5])], 2.0));
    assert!((40.0..70.0).contains(&within), "{within}");
    let above = sum(with(&mut s, &[person([0.5, Y as f32 + 2.0, 0.5])], 2.0));
    let beside = sum(with(&mut s, &[person([8.5, Y as f32, 0.5])], 2.0));
    assert_eq!((above, beside), (0.0, 0.0));
    s.bodies.drop_item(HAY, [0.5, Y as f32 + 0.5, 0.5]);
    s.bodies.drop_item(HAY, [12.5, Y as f32 + 0.5, 0.5]);
    run(&mut s, 3.0);
    assert_eq!(s.bodies.lying().count(), 1);
    s.world.set_block(4, Y, 0, WOOD_PLANKS);
    s.world.set_block(4, Y - 1, 0, WOOD_PLANKS);
    run(&mut s, 2.0);
    assert!(!s.fire.flames.is_empty(), "wood beside it catches fire");
}

#[test]
fn lava_ignited_wood_drops_ash_only_after_burning_out() {
    for (fuel, douse, ash) in [(WOOD_LOG, false, 1), (WOOD_PLANKS, false, 1), (WOOD_LOG, true, 0), (HAY, false, 0)] {
        let mut s = floor();
        s.world.set_block(1, Y - 1, 0, LAVA);
        s.world.set_block(0, Y - 1, 0, fuel);
        run(&mut s, 1.0);
        assert!(s.fire.flames.contains_key(&[0, Y - 1, 0]));
        assert!(!s.bodies.cubes.iter().any(|c| c.id == ASH));
        // Close the lava pocket so the drop lands on dry ground.
        s.world.set_block(1, Y - 1, 0, STONE);
        if douse {
            s.world.set_block(0, Y, 0, WATER);
        }
        run(&mut s, 65.0);
        assert_eq!(s.world.get_block(0, Y - 1, 0), if douse { fuel } else { AIR });
        assert_eq!(s.bodies.lying().filter(|(id, _)| *id == ASH).count(), ash);
    }
}

#[test]
fn a_saved_stream_goes_on_cooling() {
    let mut s = floor();
    s.world.set_block(0, Y, 0, LAVA);
    let mut w = World::new(164);
    w.modifications = s.world.modifications.clone();
    // Nobody is there.
    let mut s = Sim::new(w);
    run(&mut s, 90.0);
    assert_eq!((count(&s, LAVA), count(&s, BASALT)), (0, 1));
}

fn volcano(seed: u32) -> (Sim, Volcano) {
    let o = Origin::from(seed);
    let v = (0..200).find_map(|i| volcano::near(o, (i % 14 - 7) * WIDE, (i / 14 - 7) * WIDE)).unwrap();
    let mut w = World::with_land(seed, o.land);
    w.ensure_chunks_around(v.pos[0], v.pos[2], 9);
    let mut s = Sim::new(w);
    s.rough = false;
    // While it sleeps.
    s.weather.season = (0..4000).map(|i| i as f32 * 0.001).find(|t| (0..200).all(|k| awake(&v, t + k as f32 * 0.0025).is_none())).unwrap();
    (s, v)
}

fn below(v: &Volcano, far: f32) -> Person {
    person([v.pos[0] as f32 - v.way[0] * far, v.edge() as f32 + 30.0, v.pos[2] as f32 - v.way[1] * far])
}

#[test]
fn every_volcano_wakes_up_several_times_a_year() {
    let of = |seed| Volcano { pos: [0, 80, 0], way: [1.0, 0.0], seed };
    for seed in 0..40 {
        let on: Vec<bool> = (0..9600).map(|t| awake(&of(seed * 977), t as f32 / 2400.0).is_some()).collect();
        let times = (1..9600).filter(|&i| on[i] && !on[i - 1]).count() + on[0] as usize;
        let share = on.iter().filter(|o| **o).count();
        assert!((7..=9).contains(&times) && (1700..2100).contains(&share), "{times} {share}");
    }
}

/// Only the stream connected to the crater counts, not the lumps that fly out.
fn runout(w: &World, v: &Volcano) -> (f32, i32) {
    let mut seen = std::collections::HashSet::new();
    let mut front = vec![[v.pos[0], v.brim(), v.pos[2]]];
    let (mut far, mut low) = (0.0f32, v.brim());
    while let Some(cell @ [x, y, z]) = front.pop() {
        if !seen.insert(cell) || w.modifications.get(&(x, y, z)) != Some(&LAVA) {
            continue;
        }
        far = far.max(v.far(x, z));
        low = low.min(y);
        front.extend(physics::SIDES.map(|side| physics::step(cell, side)));
    }
    (far, low)
}

#[test]
fn an_eruption_from_the_first_smoke_to_cold_stone() {
    for seed in [42, 164] {
        let (mut s, v) = volcano(seed);
        let me = [below(&v, 40.0)];
        with(&mut s, &me, 3.0);
        assert!(s.volcanoes.awake.is_empty() && count(&s, LAVA) == 0);
        assert_eq!(s.volcanoes.call(&s.world, me[0].pos).map(|w| w.pos), Some(v.pos));
        let lead = 2;
        with(&mut s, &me, RUMBLES - lead as f32);
        assert_eq!(s.volcanoes.awake[0].stage(), Stage::Rumbles);
        assert_eq!(count(&s, LAVA), 0, "only smoke so far");
        let begin = std::time::Instant::now();
        let (mut most, mut lumps) = (0, 0);
        for second in 1..=SPITS as usize {
            with(&mut s, &me, 1.0);
            if second == lead + 60 {
                let (far, _) = runout(&s.world, &v);
                println!("{seed}: stream after 60 seconds reaches {far} blocks");
                assert!(far > 50.0, "{seed}: only {far} blocks after 60 seconds");
            }
            most = most.max(s.volcanoes.flowing());
            lumps = lumps.max(s.bodies.cubes.iter().filter(|c| c.id == LAVA && c.half > 0.4).count());
        }
        println!("{seed}: a step takes {:?}", begin.elapsed() / (SPITS / DT) as u32);
        let (far, low) = runout(&s.world, &v);
        println!("{seed}: {most} flowing, down to {low} of {}, {far} blocks out, {lumps} lumps in the air", v.pos[1]);
        assert!((120..=lava::ERUPTION_MOST + 80).contains(&most) && lumps > 1);
        assert!(low < v.pos[1] + 10 && far > 65.0, "{seed}: down to {low} and {far} blocks out");
        assert_eq!(s.world.get_block(v.pos[0], v.brim(), v.pos[2]), LAVA, "the crater is full");
        let stay = s.world.lines.volcano(v.pos[0], v.pos[2]);
        assert_eq!(stay, Some(v));
        with(&mut s, &me, CALMS + 80.0);
        assert!(s.volcanoes.awake.is_empty());
        assert_eq!((count(&s, LAVA), s.volcanoes.flowing()), (0, 0), "all is cold");
        assert_eq!(s.world.get_block(v.pos[0], v.rests() + 1, v.pos[2]), AIR);
        assert_eq!(s.world.get_block(v.pos[0], v.rests(), v.pos[2]), LAVA);
        let stone = count(&s, BASALT);
        assert!(stone > 100);
        // The next one finds its way through the stone of this one.
        s.volcanoes.call(&s.world, me[0].pos);
        with(&mut s, &me, RUMBLES + SPITS - 5.0);
        let again = s.world.modifications.iter().filter(|(c, id)| **id == LAVA && v.far(c.0, c.2) > 40.0).count();
        println!("{seed}: {stone} cells of stone, {again} hot ones out there the second time");
        assert!(again > 20);
        if let Ok(dir) = std::env::var("FORGER_SIGHT") {
            above(&s.world, &v, &format!("{dir}/eruption_{seed}.ppm"));
        }
    }
}

/// Who sees only a short way has just the crater in memory while it fills.
#[test]
fn lava_runs_on_when_the_slope_arrives_later() {
    let mut w = World::with_land(42, land::NEWEST);
    let (x, z) = w.start;
    let v = volcano::near(Origin { seed: 42, land: land::NEWEST }, x, z).or_else(|| sim::volcano::around(&w, [x as f32, 0.0, z as f32], 4000.0).first().copied()).unwrap();
    w.ensure_chunks_around(v.pos[0], v.pos[2], 1);
    let mut s = Sim::new(w);
    s.rough = false;
    let me = [below(&v, 40.0)];
    s.volcanoes.call(&s.world, me[0].pos);
    with(&mut s, &me, RUMBLES + 60.0);
    let out = |s: &Sim| s.world.modifications.iter().filter(|(c, id)| **id == LAVA && v.far(c.0, c.2) > 45.0).count();
    let before = out(&s);
    s.world.ensure_chunks_around(v.pos[0], v.pos[2], 9);
    with(&mut s, &me, 45.0);
    println!("{before} hot cells far out before the slope was there, {} after", out(&s));
    assert!(out(&s) > 20);
}

#[test]
fn a_crater_left_full_empties_when_somebody_comes_back() {
    let (mut s, v) = volcano(42);
    let me = [below(&v, 40.0)];
    s.volcanoes.call(&s.world, me[0].pos);
    with(&mut s, &me, RUMBLES + 60.0);
    let mut w = World::with_land(42, land::NEWEST);
    w.modifications = s.world.modifications.clone();
    let season = s.weather.season;
    let mut s = Sim::new(w);
    s.weather.season = season;
    s.world.ensure_chunks_around(v.pos[0], v.pos[2], 9);
    assert!(count(&s, LAVA) > 500);
    with(&mut s, &me, 100.0);
    assert_eq!(count(&s, LAVA), 0);
}

#[test]
fn the_mouth_is_on_the_lava_and_the_lookout_dry() {
    let (mut s, v) = volcano(42);
    let a = Awake { of: v, age: RUMBLES + SPITS * 0.5 };
    assert!((a.mouth()[1] - v.brim() as f32).abs() < 2.0 && a.force() == 1.0);
    let at = s.lookout(&v);
    assert!(v.far(at[0] as i32, at[2] as i32) < FOOT as f32 && !s.in_lava(at));
}

fn above(w: &World, v: &Volcano, path: &str) {
    let mut out = b"P6 240 240 255\n".to_vec();
    for (z, x) in (-120..120).flat_map(|z| (-120..120).map(move |x| (z, x))) {
        let (x, z) = (v.pos[0] + x, v.pos[2] + z);
        let y = w.top(x, z);
        let light = 0.75 + (y - w.top(x - 1, z - 1)) as f32 * 0.09;
        let id = w.get_block(x, y, z);
        let (r, g, b) = block::block_color(id, true, false);
        let light = if id == LAVA { 1.0 } else { light };
        out.extend([r, g, b].map(|c| (c * light * 255.0).clamp(0.0, 255.0) as u8));
    }
    std::fs::write(path, out).unwrap();
}

#[test]
fn a_single_spill_on_steps_cools_to_one_block() {
    let mut s = floor();
    let mut flow = lava::Lava::new(s.world.seed);
    // A drop onto the first step, with two more steps downhill.
    for x in 0..=2 {
        for y in Y - 1 - x..Y {
            s.world.set_block(x, y, 0, AIR);
        }
    }
    s.world.set_block(0, Y + 2, 0, LAVA);
    let mut landed = false;
    for tick in 0..450 {
        flow.step(&mut s.world, &[], 0.0, 0.2);
        assert_eq!(count(&s, LAVA) + count(&s, BASALT), 1, "tick {tick}");
        landed |= s.world.get_block(2, Y - 3, 0) == LAVA;
    }
    assert!(landed);
    assert_eq!(s.world.get_block(0, Y + 2, 0), AIR);
    assert_eq!((count(&s, BASALT), flow.flowing()), (1, 0));
}

#[test]
fn a_stack_in_a_closed_trench_keeps_its_volume_when_quenched() {
    let mut s = floor();
    let mut flow = lava::Lava::new(s.world.seed);
    for x in 0..=4 {
        for y in Y - 5..Y {
            s.world.set_block(x, y, 0, AIR);
        }
    }
    // Water beside the bottom cannot touch the stack until it falls.
    s.world.set_block(2, Y - 5, 1, WATER);
    for y in Y - 3..Y {
        s.world.set_block(2, y, 0, LAVA);
    }
    let mut hisses = 0;
    for tick in 0..450 {
        for sign in flow.step(&mut s.world, &[], 0.0, 0.2) {
            if let lava::Sign::Hisses(cell) = sign {
                assert_eq!(cell, [2, Y - 5, 0]);
                assert_eq!(s.world.get_block(2, Y - 5, 0), BASALT);
                hisses += 1;
            }
        }
        assert_eq!(count(&s, LAVA) + count(&s, BASALT), 3, "tick {tick}");
    }
    assert_eq!(hisses, 1);
    assert_eq!((count(&s, BASALT), flow.flowing()), (3, 0));
}

/// A player exposes the side of the lava lake, with more lava below the opening.
#[test]
fn digging_into_the_crater_opens_a_stream() {
    // Here the wall and the lava are on opposite sides of a chunk boundary.
    let (mut s, v) = volcano(6);
    let [x, _, z] = v.pos;
    let y = v.rests() - 1;
    let lip = x + 8;
    assert_eq!(lip.rem_euclid(16), 0);
    assert_eq!(s.world.get_block(lip - 1, y - 1, z), LAVA);
    let open = |sim: &mut Sim| {
        let by = [lip as f32 + 6.5, y as f32, z as f32 + 0.5];
        for dx in (0..4).rev() {
            sim.dig([lip + dx, y, z], by);
            assert_eq!(sim.world.get_block(lip + dx, y, z), AIR);
        }
    };
    open(&mut s);
    let edits = s.world.modifications.clone();
    let check = |sim: &mut Sim| {
        run(sim, 3.0);
        for dx in 0..4 {
            assert_eq!(sim.world.get_block(lip + dx, y, z), LAVA, "outlet at {dx}");
        }
    };
    check(&mut s);
    // Save before the first flow step, then load either side first.
    for first in [lip, lip - 1] {
        let mut w = World::with_land(s.world.seed, land::NEWEST);
        w.modifications = edits.clone();
        w.generate_chunk(first >> 4, z >> 4);
        let mut saved = Sim::new(w);
        run(&mut saved, 1.0);
        saved.world.ensure_chunks_around(x, z, 2);
        check(&mut saved);
    }

    // When the lake rose, the source itself was saved too, before or
    // after the opening in the ordered list of edits.
    for dx in [-1, 1] {
        let mut w = World::with_land(s.world.seed, land::NEWEST);
        w.modifications.insert((x + dx, v.rests() + 1, z), LAVA);
        w.modifications.insert((x, v.rests() + 1, z), AIR);
        w.ensure_chunks_around(x, z, 1);
        let mut sim = Sim::new(w);
        run(&mut sim, 1.0);
        assert_eq!(sim.world.get_block(x, v.rests() + 1, z), LAVA);
    }

    let (mut active, _) = volcano(6);
    let me = [below(&v, 40.0)];
    active.volcanoes.call(&active.world, me[0].pos);
    with(&mut active, &me, RUMBLES + 80.0);
    assert!(active.volcanoes.flowing() >= lava::MOST);
    open(&mut active);
    with(&mut active, &me, 3.0);
    assert_eq!(active.world.get_block(lip + 3, y, z), LAVA, "the full crater also drains");
}

#[test]
fn a_cut_channel_cannot_feed_the_lower_slope() {
    let mut s = floor();
    let mut flow = lava::Lava::new(s.world.seed);
    // A natural source behind a two-cell channel with a closed end.
    for x in 0..3 {
        s.world.set_block(x, Y - 1, 0, AIR);
    }
    s.world.set_block(0, Y - 1, 0, LAVA);
    s.world.modifications.remove(&(0, Y - 1, 0));
    for _ in 0..10 {
        flow.step(&mut s.world, &[], 0.0, 0.2);
    }
    assert_eq!(count(&s, LAVA), 2);
    s.world.set_block(1, Y - 1, 0, STONE);
    for y in Y - 4..Y - 1 {
        s.world.set_block(2, y, 0, AIR);
    }
    for _ in 0..450 {
        flow.step(&mut s.world, &[], 0.0, 0.2);
        assert_eq!(count(&s, LAVA) + count(&s, BASALT), 1);
    }
    assert_eq!(s.world.get_block(2, Y - 4, 0), BASALT);
}

#[test]
fn an_active_slope_does_not_feed_a_sealed_pocket_or_consume_its_floor() {
    let mut s = floor();
    let mut flow = lava::Lava::new(s.world.seed);
    let v = Volcano { pos: [30, Y - 20, 0], way: [-1.0, 0.0], seed: 164 };
    for x in 0..=3 {
        s.world.set_block(x, Y - 1, 0, AIR);
    }
    s.world.set_block(0, Y - 1, 0, LAVA);
    s.world.modifications.remove(&(0, Y - 1, 0));
    for _ in 0..10 {
        flow.step(&mut s.world, &[v], 0.0, 0.2);
    }
    assert_eq!(count(&s, LAVA), 3);
    s.world.set_block(1, Y - 1, 0, STONE);
    // A separate drop sits on an old deposit within the same eruption radius.
    s.world.set_block(8, Y - 1, 0, BASALT);
    s.world.set_block(8, Y, 0, LAVA);
    for _ in 0..450 {
        flow.step(&mut s.world, &[v], 0.0, 0.2);
        assert_eq!(count(&s, LAVA) + count(&s, BASALT), 4);
    }
    assert_eq!((flow.flowing(), count(&s, BASALT)), (0, 4));
}
