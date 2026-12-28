//! Rafts and carts, without a window.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use block::*;
use physics::bodies::Bodies;
use physics::craft::{footing, Refusal};
use physics::flow::Flow;
use physics::structure::falling;
use world::{World, SEA_LEVEL};

const DT: f32 = 1.0 / 60.0;
const ME: u32 = 1;
const NORTH: math::V3 = [0.0, 0.0, -1.0];

struct Yard {
    w: World,
    b: Bodies,
    f: Flow,
    wind: [f32; 2],
}

impl Yard {
    /// A basin of water from z -40 to 10, four deep, land south of it.
    fn new() -> Self {
        let mut w = World::new(164);
        w.ensure_chunks_around(0, 0, 4);
        for x in -20i32..=20 {
            for z in -42..=30 {
                for y in SEA_LEVEL - 6..=SEA_LEVEL + 40 {
                    let wall = z > 10 || z < -40 || x.abs() == 20 || y < SEA_LEVEL - 3;
                    let id = if y > SEA_LEVEL { AIR } else if wall { BEDROCK } else { WATER };
                    w.set_block(x, y, z, id);
                }
            }
        }
        Self { w, b: Bodies::new(1), f: Flow::default(), wind: [0.0; 2] }
    }

    fn raft(&mut self, floor: block::Id) {
        for x in -1..=1 {
            for z in -2..=2 {
                self.w.set_block(x, SEA_LEVEL, z, floor);
            }
        }
        self.w.set_block(0, SEA_LEVEL + 1, -1, HELM);
    }

    /// A cart three by four with four wheels, south on the land.
    fn cart(&mut self) {
        let y = SEA_LEVEL + 1;
        for x in -1..=1 {
            for z in 24..=27 {
                self.w.set_block(x, y + 1, z, WOOD_PLANKS);
            }
        }
        for (x, z) in [(-1, 24), (1, 24), (-1, 27), (1, 27)] {
            self.w.set_block(x, y, z, WHEEL);
        }
        self.w.set_block(0, y + 2, 25, HELM);
    }

    fn board(&mut self, helm: [i32; 3]) -> Result<(), Refusal> {
        self.b.board(&mut self.w, &mut self.f, ME, helm, NORTH)
    }

    fn run(&mut self, seconds: f32, wish: [f32; 2]) {
        self.b.steer(ME, wish);
        for _ in 0..(seconds / DT) as usize {
            self.b.sail(&mut self.w, &mut self.f, |id| id == ME, self.wind, DT);
            self.f.step(&mut self.w);
        }
    }

    fn me(&self) -> math::V3 {
        let (body, seat) = self.b.riding(ME).unwrap();
        body.point(seat)
    }

    fn count(&self, id: block::Id) -> usize {
        self.w.modifications.values().filter(|&&other| other == id).count()
    }
}

#[test]
fn a_raft_floats_sails_turns_and_moors() {
    let mut y = Yard::new();
    y.raft(WOOD_PLANKS);
    let water = y.count(WATER);
    // A moored raft is no loose building.
    assert!(falling(&y.w, &[[2, SEA_LEVEL, 0]]).is_empty());
    y.board([0, SEA_LEVEL + 1, -1]).unwrap();
    assert_eq!(y.count(WOOD_PLANKS), 0);
    assert_eq!(y.count(WATER), water + 15, "the water closes");
    y.run(4.0, [0.0, 0.0]);
    let rest = y.me();
    println!("feet {rest:?}, water ends at {}", SEA_LEVEL + 1);
    assert!((rest[1] - SEA_LEVEL as f32 - 1.0).abs() < 0.8 && rest[1] > SEA_LEVEL as f32 + 1.0, "deck above water");
    y.run(4.0, [1.0, 0.0]);
    let sailed = y.me();
    assert!(sailed[2] < rest[2] - 8.0 && (sailed[0] - rest[0]).abs() < 0.1, "{sailed:?}");
    y.run(1.5, [1.0, 1.0]);
    let (body, _) = y.b.riding(ME).unwrap();
    assert!(body.yaw() > 0.4, "right is right: {}", body.yaw());
    assert!(y.me()[0] > sailed[0] + 0.3);
    // The wall of the basin holds.
    y.run(12.0, [1.0, 0.0]);
    assert!(y.me()[0] < 20.0 && y.me()[2] > -41.0, "{:?}", y.me());
    let at = y.me();
    y.b.leave(ME);
    y.run(0.1, [0.0; 2]);
    assert!(y.b.bodies.is_empty());
    assert_eq!((y.count(WOOD_PLANKS), y.count(HELM)), (15, 1));
    let foot = footing(&y.w, at);
    assert!(math::length(math::sub(foot, at)) < 3.0);
    // And off again from the new place.
    let helm = *y.w.modifications.iter().find(|(_, id)| **id == HELM).unwrap().0;
    y.board([helm.0, helm.1, helm.2]).unwrap();
}

#[test]
fn a_cart_rolls_climbs_a_block_and_stops_at_a_wall() {
    let mut y = Yard::new();
    y.cart();
    for x in -6..=6 {
        for z in 12..=18 {
            y.w.set_block(x, SEA_LEVEL + 1, z, STONE);
        }
        for up in 1..=4 {
            y.w.set_block(x, SEA_LEVEL + up, 11, BEDROCK);
        }
    }
    y.board([0, SEA_LEVEL + 3, 25]).unwrap();
    y.run(1.0, [0.0; 2]);
    let before = y.me();
    y.run(6.0, [1.0, 0.0]);
    let after = y.me();
    println!("{before:?} -> {after:?}");
    assert!((after[1] - before[1] - 1.0).abs() < 0.1, "one block up");
    assert!(after[2] < 16.0 && after[2] > 12.0, "stops at the wall");
    y.b.leave(ME);
    y.run(0.1, [0.0; 2]);
    assert_eq!((y.count(WHEEL), y.count(WOOD_PLANKS), y.count(HELM)), (4, 12, 1));
}

#[test]
fn a_cart_rolls_into_the_water_and_no_block_gets_lost() {
    let mut y = Yard::new();
    y.cart();
    y.board([0, SEA_LEVEL + 3, 25]).unwrap();
    y.run(20.0, [1.0, 0.3]);
    let at = y.me();
    assert!(at.iter().all(|v| v.is_finite()) && at[1] > SEA_LEVEL as f32 - 4.0, "{at:?}");
    y.b.leave(ME);
    y.run(0.1, [0.0; 2]);
    let things = y.b.cubes.len();
    assert_eq!(y.count(WHEEL) + y.count(WOOD_PLANKS) + y.count(HELM) + things, 17);
}

#[test]
fn stone_sinks_large_things_stay_and_dry_hulls_need_wheels() {
    let mut y = Yard::new();
    y.raft(BRICK);
    assert_eq!(y.board([0, SEA_LEVEL + 1, -1]), Err(Refusal::TooHeavy));
    let mut y = Yard::new();
    for i in 0..12 * 9 {
        y.w.set_block(i % 12 - 6, SEA_LEVEL, i / 12 - 8, WOOD_PLANKS);
    }
    y.w.set_block(0, SEA_LEVEL + 1, -4, HELM);
    assert_eq!(y.board([0, SEA_LEVEL + 1, -4]), Err(Refusal::TooLarge));
    y.w.set_block(0, SEA_LEVEL + 1, 22, HELM);
    assert_eq!(y.board([0, SEA_LEVEL + 1, 22]), Err(Refusal::NoWheels));
    assert_eq!(y.count(HELM), 2, "nothing was taken away");
}

#[test]
fn gates_turn_with_the_craft() {
    for n in 0..4 {
        assert_eq!(gate(turned(gate_cell(GATE_OR, 1, true), n)), Some((GATE_OR, (1 + n) % 4, true)));
    }
    assert_eq!(turned(LAMP_ON, 3), LAMP_ON);
}

/// A mast with a sheet of cloth three wide and three high, one block above
/// the deck. It is spread across the course or along the keel.
fn rigged(y: &mut Yard, across: bool) {
    y.raft(WOOD_PLANKS);
    for up in 1..=5 {
        y.w.set_block(0, SEA_LEVEL + up, 1, WOOD_LOG);
    }
    let cloth = set_cell(Set { item: SAIL, direction: !across as u8, second: false, open: false });
    for (a, up) in (-1..=1).flat_map(|a| (3..=5).map(move |up| (a, up))) {
        if across {
            y.w.set_block(a, SEA_LEVEL + up, 0, cloth);
        } else {
            y.w.set_block(0, SEA_LEVEL + up, 2 + a + 1, cloth);
        }
    }
    y.board([0, SEA_LEVEL + 1, -1]).unwrap();
    y.run(2.0, [0.0; 2]);
}

/// Blocks a second to the north after a few seconds under way.
fn pace(across: bool, wind: [f32; 2]) -> f32 {
    let mut y = Yard::new();
    rigged(&mut y, across);
    y.wind = wind;
    y.run(2.5, [1.0, 0.0]);
    let from = y.me()[2];
    y.run(1.0, [1.0, 0.0]);
    from - y.me()[2]
}

#[test]
fn sails_pull_with_the_wind_and_not_against_it() {
    let calm = pace(true, [0.0; 2]);
    let (astern, abeam, against) = (pace(true, [0.0, -0.8]), pace(true, [0.8, 0.0]), pace(true, [0.0, 0.8]));
    println!("across: calm {calm}, astern {astern}, abeam {abeam}, against {against}");
    assert!(astern > calm + 4.0 && abeam > calm + 1.0 && abeam < astern && against < calm - 0.5);
    let (astern, abeam, close, against) = (pace(false, [0.0, -0.8]), pace(false, [0.8, 0.0]), pace(false, [0.62, 0.5]), pace(false, [0.0, 0.8]));
    println!("along: astern {astern}, abeam {abeam}, close {close}, against {against}");
    assert!(abeam > astern + 1.0 && close > calm + 1.0 && (against - calm).abs() < 0.3);
}

#[test]
fn a_ship_leans_away_from_the_wind_and_stands_up_again() {
    let mut y = Yard::new();
    rigged(&mut y, false);
    let up = |y: &Yard| y.b.riding(ME).unwrap().0.turn.apply([0.0, 1.0, 0.0]);
    y.wind = [0.8, 0.0];
    y.run(2.5, [1.0, 0.0]);
    let lean = up(&y)[0];
    assert!((0.05..0.3).contains(&lean), "{lean}");
    assert!(y.b.riding(ME).unwrap().0.yaw().abs() < 0.02);
    y.run(4.0, [0.0; 2]);
    assert!(up(&y)[0].abs() < 0.01);
    // It moors with all of its cloth.
    y.b.leave(ME);
    y.run(0.1, [0.0; 2]);
    let cloth = y.w.modifications.values().filter(|id| item(**id) == SAIL).count();
    assert!(y.b.bodies.is_empty() && cloth == 9);
}

#[test]
fn thin_ice_breaks_at_the_bow_and_thick_ice_holds_a_ship() {
    let way = |cm: f32| {
        let mut y = Yard::new();
        y.raft(WOOD_PLANKS);
        y.board([0, SEA_LEVEL + 1, -1]).unwrap();
        y.run(1.0, [0.0, 0.0]);
        let from = y.me()[2];
        y.w.ice.grown = cm;
        y.run(3.0, [1.0, 0.0]);
        (from - y.me()[2], y.w.ice.holes.len())
    };
    // The basin is shallow, so nearly all of it counts.
    let (open, thin, thick) = (way(0.0), way(12.0), way(34.0));
    println!("open {open:?} thin {thin:?} thick {thick:?}");
    assert!(open.0 > 8.0 && open.1 == 0);
    assert!(thin.0 > 0.8 && thin.0 < open.0 * 0.8 && thin.1 > 0);
    assert!(thick.0 < 0.1 && thick.1 == 0);
}

#[test]
fn a_raft_rides_the_waves_of_a_storm() {
    let mut season = 1.0;
    let mut ride = |force: f32| {
        let mut y = Yard::new();
        y.raft(WOOD_PLANKS);
        y.board([0, SEA_LEVEL + 1, -1]).unwrap();
        let (mut low, mut high, mut tilt, mut jerk) = (f32::MAX, f32::MIN, 0.0f32, 0.0f32);
        let mut last = None;
        for i in 0..60 * 40 {
            season += DT / 2400.0;
            y.w.sea.follow(season, force);
            y.run(DT * 1.01, [0.0; 2]);
            if i < 300 {
                continue;
            }
            let (body, _) = y.b.riding(ME).unwrap();
            let up = body.turn.apply([0.0, 1.0, 0.0]);
            let at = body.moved[1];
            tilt = tilt.max(math::sqrt(up[0] * up[0] + up[2] * up[2]));
            jerk = jerk.max(last.map_or(0.0, |l: f32| (at - l).abs() / DT));
            last = Some(at);
            (low, high) = (low.min(at), high.max(at));
        }
        println!("force {force}: heave {:.2}, tilt {:.1} degrees, {jerk:.2} blocks per second", high - low, tilt.to_degrees());
        (high - low, tilt.to_degrees(), jerk)
    };
    let calm = ride(0.07);
    assert!(calm.0 < 0.15 && calm.1 < 2.0, "{calm:?}");
    let storm = ride(1.0);
    assert!(storm.0 > 0.6 && storm.1 > 6.0 && storm.1 < 28.0 && storm.2 < 4.0, "{storm:?}");
}

/// Let ships at anchor ride for a while. Returns heave, tilt and fastest rise.
fn anchor(y: &mut Yard, force: f32, seconds: f32) -> (f32, f32, f32) {
    let (mut low, mut high, mut tilt, mut jerk) = (f32::MAX, f32::MIN, 0.0f32, 0.0f32);
    let mut last: Option<f32> = None;
    y.w.sea.fine = true;
    for i in 0..(seconds / DT) as usize {
        y.w.sea.follow(1.0 + i as f32 * DT / 2400.0, force);
        y.b.moored.step(&mut y.w, DT);
        let Some(ship) = y.b.moored.ships.first() else { continue };
        let up = ship.body.turn.apply([0.0, 1.0, 0.0]);
        let at = ship.body.moved[1];
        tilt = tilt.max(math::sqrt(up[0] * up[0] + up[2] * up[2]).to_degrees());
        jerk = jerk.max(last.map_or(0.0, |l| (at - l).abs() / DT));
        last = Some(at);
        (low, high) = (low.min(at), high.max(at));
    }
    (high - low, tilt, jerk)
}

#[test]
fn a_ship_at_anchor_rides_the_waves_and_stays_blocks() {
    let mut y = Yard::new();
    y.raft(WOOD_PLANKS);
    let before = y.w.modifications.clone();
    let calm = anchor(&mut y, 0.07, 20.0);
    let storm = anchor(&mut y, 1.0, 20.0);
    println!("at anchor, heave, tilt, speed: calm {calm:?}, storm {storm:?}");
    assert_eq!(y.b.moored.ships.len(), 1);
    assert!(calm.0 < 0.2 && storm.0 > 0.6 && storm.1 > 5.0 && storm.1 < 28.0 && storm.2 < 4.5, "{storm:?}");
    assert!(y.w.modifications == before, "it is still there for everybody else");
    let ship = &y.b.moored.ships[0];
    assert!(ship.body.place([0, SEA_LEVEL, 0])[1] + 0.5 > SEA_LEVEL as f32 + 1.2 + y.w.swell(0.5, 0.5), "the deck is dry");
    // Water is seen below, and nothing of the ship in its cells.
    assert_eq!((y.w.seen(0, SEA_LEVEL, 0), y.w.seen(0, SEA_LEVEL + 1, -1)), (WATER, AIR));
    // Somebody on deck goes along, and still finds the helm.
    let feet = [0.5, SEA_LEVEL as f32 + 1.0, 0.5];
    let ship = y.b.moored.below(feet).unwrap();
    assert!((ship.point(feet)[1] - feet[1] - ship.moved[1]).abs() < 0.2);
    let eye = ship.point([0.5, SEA_LEVEL as f32 + 2.6, 0.5]);
    let ray = math::normalize(math::sub(ship.place([0, SEA_LEVEL + 1, -1]), eye));
    let (at, way) = y.b.moored.still(eye, ray, 5.0);
    let near = |a: math::V3, b: math::V3| math::length(math::sub(a, b)) < 0.02;
    assert!(near(at, [0.5, SEA_LEVEL as f32 + 2.6, 0.5]));
    assert!(near(way, math::normalize(math::sub([0.5, SEA_LEVEL as f32 + 1.5, -0.5], at))));
}

#[test]
fn what_is_held_does_not_rock() {
    let still = |change: &dyn Fn(&mut Yard)| {
        let mut y = Yard::new();
        y.raft(WOOD_PLANKS);
        change(&mut y);
        anchor(&mut y, 1.0, 1.5);
        y.b.moored.ships.is_empty() && y.w.seen(0, SEA_LEVEL, 0) == y.w.get_block(0, SEA_LEVEL, 0)
    };
    assert!(!still(&|_| {}));
    // Stone as cargo, no helm, a hull of stone.
    assert!(still(&|y| y.w.set_block(1, SEA_LEVEL + 1, 1, COBBLESTONE)));
    assert!(still(&|y| y.w.set_block(0, SEA_LEVEL + 1, -1, AIR)));
    assert!(still(&|y| y.raft(BRICK)));
    // Without waves on the picture blocks are blocks.
    let mut y = Yard::new();
    y.raft(WOOD_PLANKS);
    anchor(&mut y, 1.0, 1.5);
    y.w.sea.fine = false;
    (0..70).for_each(|_| y.b.moored.step(&mut y.w, DT));
    assert!(y.b.moored.ships.is_empty() && y.w.seen(0, SEA_LEVEL, 0) == WOOD_PLANKS);
}

#[test]
fn a_pier_and_the_ground_stand_in_the_way() {
    let mut y = Yard::new();
    y.raft(WOOD_PLANKS);
    // A pier of stone along one side, and a rock below.
    for z in -4..=4 {
        for up in -3..=2 {
            y.w.set_block(2, SEA_LEVEL + up, z, COBBLESTONE);
        }
    }
    y.w.set_block(0, SEA_LEVEL - 1, 0, COBBLESTONE);
    let (heave, ..) = anchor(&mut y, 1.0, 20.0);
    println!("beside a pier it heaves by {heave:.2}");
    assert!(heave > 0.3 && y.b.moored.ships[0].body.moved[1] > -0.02);
    // A hut on the shore is no ship.
    let mut y = Yard::new();
    for (x, up) in (-1..=1).flat_map(|x| (1..=3).map(move |up| (x, up))) {
        y.w.set_block(x, SEA_LEVEL + up, 11, WOOD_PLANKS);
    }
    y.w.set_block(0, SEA_LEVEL, 10, WOOD_PLANKS);
    y.w.set_block(0, SEA_LEVEL + 1, 10, HELM);
    anchor(&mut y, 1.0, 1.5);
    assert!(y.b.moored.ships.is_empty());
}

#[test]
fn getting_on_and_off_makes_no_jump() {
    let mut y = Yard::new();
    y.raft(WOOD_PLANKS);
    let helm = [0, SEA_LEVEL + 1, -1];
    anchor(&mut y, 1.0, 5.3);
    let lay = y.b.moored.ships[0].body.place(helm);
    y.board(helm).unwrap();
    let (body, _) = y.b.riding(ME).unwrap();
    assert!(math::length(math::sub(body.place(helm), lay)) < 0.05);
    // The bodies stop being drawn as a ship at anchor in the same step.
    y.b.moored.step(&mut y.w, DT);
    assert!(y.b.moored.ships.is_empty() && y.w.seen(0, SEA_LEVEL, 0) == WATER);
    y.run(4.0, [1.0, 0.3]);
    let (body, _) = y.b.riding(ME).unwrap();
    let was = body.place(helm);
    y.b.leave(ME);
    y.b.sail(&mut y.w, &mut y.f, |id| id == ME, [0.0; 2], DT);
    y.b.moored.step(&mut y.w, DT);
    let ship = &y.b.moored.ships[0].body;
    let far = math::length(math::sub(ship.place(ship.parts[0].0), was));
    println!("the helm moves by {far:.2} when somebody gets off");
    assert!(far < 0.3);
    anchor(&mut y, 1.0, 12.0);
    let off = y.b.moored.ships[0].body.moved;
    assert!(off[0].abs() < 0.05 && off[2].abs() < 0.05, "it comes to its berth: {off:?}");
}
