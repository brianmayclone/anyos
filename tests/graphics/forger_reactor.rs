//! The rules of the reactor and of the research that leads to it.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
pub mod i18n {
    pub fn lang() -> &'static str {
        "en"
    }
}
#[path = "../../libs/libforger/src/inventory.rs"]
mod inventory;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/circuit.rs"]
mod circuit;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/machines.rs"]
mod machines;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../apps/forger/src/mesh.rs"]
mod mesh;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../apps/forger/src/render/glow.rs"]
mod glow;
#[path = "../../apps/forger/src/render/surface.rs"]
mod surface;
#[path = "../../apps/forger/src/textures.rs"]
mod textures;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

#[path = "../../libs/libforger/src/tokamak.rs"]
mod tokamak;
#[path = "../../libs/libforger/src/reactor.rs"]
mod reactor;
#[path = "../../libs/libforger/src/research.rs"]
mod research;

use reactor::{Alarm, Core, Plant, Yield, BREAKS, FULL, WARM};
use research::{Deed, Missing, Research, Topic, STUDIES};

const GOOD: Plant = Plant { flow: 1.0, turbines: 4000.0, hull: 1.0, guard: false };

fn run(core: &mut Core, plant: &Plant, seconds: u32) -> Yield {
    let mut all = Yield::default();
    for _ in 0..seconds * 10 {
        let y = core.step(plant, 0.1);
        all = Yield { stopped: all.stopped | y.stopped, melted: all.melted | y.melted, ..y };
    }
    all
}

#[test]
fn a_well_built_plant_runs_quietly_and_gives_power() {
    let mut core = Core::fresh();
    assert_eq!(run(&mut core, &GOOD, 60).power, 0.0, "nothing happens with the rods in");
    core.rods = 0.0;
    let y = run(&mut core, &GOOD, 600);
    println!("full power: {:.0} degrees, {:.0} kW, rays {:.4}", core.heat, y.power, y.rays);
    assert_eq!(core.alarm(), Alarm::Quiet);
    assert!(core.heat < WARM && y.power > FULL * 0.3 && y.rays < 0.01);
    let full = y.power;
    core.rods = 0.4;
    let y = run(&mut core, &GOOD, 600);
    assert!(y.power > 0.0 && y.power < full * 0.8, "rods set the power: {}", y.power);
}

#[test]
fn a_stopped_core_still_needs_its_pumps() {
    let mut core = Core::fresh();
    core.rods = 0.0;
    run(&mut core, &GOOD, 1500);
    core.rods = 1.0;
    let dry = Plant { flow: 0.0, ..GOOD };
    let (mut left, mut cooled) = (core, core);
    // The heat of the used fuel is enough to break it, but it takes minutes.
    let mut minutes = 0;
    while left.heat < BREAKS {
        assert_eq!(run(&mut left, &dry, 60).power, 0.0, "no water, no steam");
        minutes += 1;
        assert!(minutes < 40, "{:.0} degrees", left.heat);
    }
    println!("stopped and dry: breaks after {minutes} minutes");
    assert!(minutes >= 4);
    run(&mut cooled, &GOOD, 1200);
    assert!(cooled.heat < 100.0 && cooled.alarm() == Alarm::Quiet);
}

#[test]
fn without_water_it_melts_unless_the_rods_fall_by_themselves() {
    let dry = Plant { flow: 0.0, ..GOOD };
    let mut core = Core::fresh();
    core.rods = 0.0;
    run(&mut core, &GOOD, 300);
    let mut seconds = 0;
    while !run(&mut core, &dry, 1).melted {
        seconds += 1;
        assert!(seconds < 600);
    }
    println!("melts after {seconds} s");
    assert!(seconds > 30, "there is time to act");
    assert!(core.heat > BREAKS && core.alarm() == Alarm::Molten);
    // It stays dangerous, a hull keeps most of it in.
    let open = run(&mut core.clone(), &Plant { hull: 0.0, ..dry }, 5).rays;
    let closed = run(&mut core, &dry, 5).rays;
    assert!(open > 0.9 && closed < 0.05, "{open} {closed}");

    let mut safe = Core::fresh();
    safe.rods = 0.0;
    run(&mut safe, &GOOD, 300);
    let y = run(&mut safe, &Plant { guard: true, ..dry }, 200);
    assert!(y.stopped && !y.melted && safe.rods == 1.0);
}

#[test]
fn fuel_gets_used_up_and_a_long_pause_changes_nothing() {
    let mut core = Core::fresh();
    core.rods = 0.0;
    run(&mut core, &GOOD, 3600);
    assert!((0.4..0.6).contains(&core.fuel), "{}", core.fuel);
    let (mut a, mut b) = (Core::fresh(), Core::fresh());
    (a.rods, b.rods) = (0.2, 0.2);
    run(&mut a, &GOOD, 60);
    (0..6).for_each(|_| { b.step(&GOOD, 10.0); });
    assert!((a.heat - b.heat).abs() < 6.0 && (a.fuel - b.fuel).abs() < 0.001, "{a:?} {b:?}");
}

#[test]
fn every_topic_can_be_reached_and_none_too_early() {
    for (i, s) in STUDIES.iter().enumerate() {
        assert_eq!(s.topic as usize, i, "{}", s.name);
    }
    let much = |_| u16::MAX;
    let mut r = Research::default();
    assert_eq!(r.open().map(|s| s.topic).collect::<Vec<_>>(), [Topic::Metals]);
    assert!(r.finish(Topic::Fusion, &much).is_none());
    r.deeds = [u32::MAX; research::DEEDS];
    let mut order = Vec::new();
    loop {
        let next = r.open().next().map(|s| s.topic);
        let Some(next) = next else { break };
        assert!(r.finish(next, &much).is_some());
        assert!(r.finish(next, &much).is_none(), "only once");
        order.push(next);
    }
    assert_eq!(order.len(), STUDIES.len());
    assert!(!r.knows(Topic::Fusion) || order.iter().position(|t| *t == Topic::Fusion) > order.iter().position(|t| *t == Topic::Safety));
}

#[test]
fn samples_and_deeds_both_count() {
    let mut r = Research { known: 1, ..Default::default() };
    let steam = &STUDIES[Topic::Steam as usize];
    let some = |id| if id == block::IRON { 5 } else { 99 };
    let missing: Vec<_> = r.missing(steam, &some).collect();
    assert_eq!(missing, [Missing::Sample(block::IRON, 7), Missing::Deed(Deed::SteamWay, 3)]);
    r.add(Deed::SteamWay, 2);
    r.add(Deed::SteamWay, 1);
    r.reach(Deed::Depth, 40);
    r.reach(Deed::Depth, 12);
    assert_eq!(r.deeds[Deed::Depth as usize], 40);
    assert_eq!(r.finish(Topic::Steam, &|_| 99), Some(steam.samples));
    assert!(r.knows(Topic::Steam) && !r.knows(Topic::Turbines));
}
