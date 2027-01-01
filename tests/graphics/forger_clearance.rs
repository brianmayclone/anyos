//! Side clearance using the near mesh, including heads, antlers, feet and tails.
//! rustc --edition 2021 -O --test tests/graphics/forger_clearance.rs
//! Add --cfg before to measure the old poses on a tree without make_room.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/angling.rs"]
mod angling;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/life.rs"]
mod life;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/prints.rs"]
mod prints;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../apps/forger/src/textures.rs"]
mod textures;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use life::{Creature, Species};
use render::movers::Movers;
use world::World;

#[path = "../../apps/forger/src/render"]
mod render {
    mod automaton;
    mod beasts;
    mod detail;
    mod dwellers;
    mod faces;
    mod figures;
    mod flesh;
    mod living;
    mod footing;
    mod skin;
    mod sleepers;
    mod spider;
    mod wildlife;
    mod tackle;

    #[test]
    fn pike_turn_upwards_without_losing_their_width() {
        use crate::angling::fish::{Fish, Kind};
        let mut mesh = movers::Movers::default();
        let mut fish = Fish::new(1, Kind::Pike, 4.0, [0.; 3]);
        let mut counts = Vec::new();
        for distance in [2., 9., 16.] {
            mesh.eye = [0., 0., distance];
            for dy in [-1., 1.] {
                fish.ahead = [if dy < 0. { 1e-8 } else { 0. }, dy, 0.];
                mesh.vertices.clear();
                mesh.fish(&fish);
                assert!(mesh.vertices.iter().all(|n| n.is_finite()));
                for axis in [0, 2] {
                    assert!(mesh.vertices.chunks_exact(10).any(|p| p[axis].abs() > 0.03));
                }
            }
            counts.push(mesh.vertices.len());
        }
        assert!(counts[0] > counts[1] && counts[1] > counts[2], "{counts:?}");
    }

    // Keep the real skin and foot animation. No gear, loads or floating hearts.
    pub mod movers {
        use crate::math::{Turn, V3};
        #[derive(Default)]
        pub struct Movers {
            pub vertices: Vec<f32>,
            pub(super) grains: super::living::Grains,
            pub eye: V3,
            pub(super) skin: super::skin::Skin,
            pub(super) footing: super::footing::Footing,
            pub(super) bench: Option<crate::land::cove::Cove>,
        }
        impl Movers {
            pub fn vertex(&mut self, p: V3, uv: [f32; 2], light: f32, n: V3, through: f32) {
                self.vertices.extend_from_slice(&[p[0], p[1], p[2], uv[0], uv[1], light, n[0], n[1], n[2], through]);
            }
            pub fn cuboid(&mut self, _: V3, _: &Turn, _: V3, _: crate::block::Id, _: f32, _: u8) {
                unreachable!()
            }
            pub fn suit(&mut self, _: &super::skin::Stand, _: f32) {
                unreachable!()
            }
            pub fn diving_gear(&mut self, _: &super::skin::Stand, _: f32) {
                unreachable!()
            }
        }
    }
}

// Unused player, bed and rope paths in the same rendering modules.
mod mesh {
    pub const FLOATS_PER_VERTEX: usize = 10;
    pub fn beam(_: &mut Vec<f32>, _: crate::math::V3, _: crate::math::V3, _: f32, _: f32, _: crate::block::Id) {
        unreachable!()
    }
    pub fn rope(_: &mut Vec<f32>, _: crate::math::V3, _: crate::math::V3) {
        unreachable!()
    }
}
mod sim {
    pub mod pair { pub const RESTS: u32 = u32::MAX; }
    pub mod beds {
        #[derive(Clone, Copy)]
        pub struct Berth {
            pub feet: crate::math::V3,
            pub up: crate::math::V3,
        }
    }
}
mod survival {
    #[derive(PartialEq)]
    pub enum Outfit {
        None,
        Diving,
        Suit,
        Chitin,
    }
}
mod session {
    pub struct Shown {
        pub id: u32,
        pub pos: crate::math::V3,
        pub yaw: f32,
        pub pitch: f32,
        pub stride: f32,
        pub gear: crate::survival::Outfit,
    }
}
mod net {
    pub mod server {
        pub fn turned(_: f32) -> crate::math::V3 {
            unreachable!()
        }
    }
}

fn gorge() -> World {
    let mut world = World::new(164);
    world.ensure_chunks_around(0, 0, 1);
    for z in -5..=5 {
        for x in -1..=2 {
            world.set_block(x, 150, z, block::BEDROCK);
            for y in 151..156 {
                let wall = x == -1 || x == 2;
                world.set_block(x, y, z, if wall { block::STONE } else { block::AIR });
            }
        }
    }
    world
}

#[test]
fn two_blocks_between_stone_walls() {
    let world = gorge();
    assert_eq!(world.get_block(-1, 155, 0), block::STONE);
    let mut mesh = Movers::default();
    mesh.eye = [1.0, 152.5, 3.0];
    let mut failures = 0;
    for species in (0..=u8::MAX).filter_map(Species::from_u8) {
        let mut bad = 0;
        let mut worst = 0.0f32;
        let radius = species.size().0;
        for x in [radius, 2.0 - radius] {
            for i in 0..16 {
                let angle = std::f32::consts::TAU * i as f32 / 16.0;
                let mut c = Creature::shown(1, species, [x, 151.0, 0.5]);
                c.grounded = true;
                if species == Species::Bat {
                    c.vel[2] = 0.5;
                }
                for step in 0..3 {
                    c.pos[0] = x;
                    c.ahead = [angle.cos(), 0.0, angle.sin()];
                    c.stride = step as f32 * 0.4;
                    c.pose(if step == 0 { 1.0 } else { 0.2 });
                    #[cfg(not(before))]
                    c.make_room(&world);
                    let depth = overlap(&mut mesh, &c, 1000 + step * 200);
                    worst = worst.max(depth);
                    bad += (depth > 0.0001) as usize;
                }
            }
        }
        println!("{species:?} clipped {bad}/96, deepest {worst:.6} blocks");
        failures += bad;
    }
    assert_eq!(failures, 0);
}

fn overlap(mesh: &mut Movers, c: &Creature, now: u32) -> f32 {
    mesh.vertices.clear();
    mesh.creature(c, now);
    assert!(!mesh.vertices.is_empty());
    assert_eq!(mesh.vertices.len() % 30, 0);
    let mut depth = 0.0f32;
    for v in mesh.vertices.chunks_exact(10) {
        assert!(v[..3].iter().all(|n| n.is_finite()));
        if (151.0..156.0).contains(&v[1]) {
            depth = depth.max(-v[0]).max(v[0] - 2.0);
        }
    }
    depth
}

/// A minute per species at 60 Hz. Replay identical desired poses on the two
/// sides of the gorge, sampling the actual mesh at 10 Hz. Alternate walking
/// with pauses long enough for the animal to graze.
#[test]
fn turns_and_grazing() {
    let world = gorge();
    let mut mesh = Movers::default();
    mesh.eye = [1.0, 152.5, 3.0];
    let mut failures = 0;
    for species in (0..=u8::MAX).filter_map(Species::from_u8) {
        let mut c = Creature::shown(5, species, [1.0, 151.0, 0.5]);
        c.grounded = true;
        if species == Species::Bat {
            c.vel[2] = 0.5;
        }
        let mut bad = 0;
        let mut worst = 0.0f32;
        let mut grazed = false;
        for frame in 0..3600 {
            let time = frame as f32 / 60.0;
            let radius = species.size().0.min(0.36);
            c.pos[0] = 1.0 + (1.0 - radius) * (time * 1.7).sin();
            c.pos[2] = 0.5 + (time * 0.85).cos();
            c.ahead = [(time * 2.3).cos(), 0.0, (time * 2.3).sin()];
            c.farm.genes.female = frame >= 1800;
            if frame % 240 < 90 {
                c.stride += 0.036;
            }
            c.pose(1.0 / 60.0);
            grazed |= c.nod > 0.9;
            #[cfg(not(before))]
            c.make_room(&world);
            if frame % 6 == 0 {
                let depth = overlap(&mut mesh, &c, frame * 1000 / 60);
                worst = worst.max(depth);
                bad += (depth > 0.0001) as usize;
            }
        }
        assert!(grazed);
        println!("{species:?} clipped {bad}/600, deepest {worst:.6} blocks");
        failures += bad;
    }
    assert_eq!(failures, 0);
}

/// Follow the simulation rather than imposing a pose. A person alternately
/// approaches from either end. Measure actual travel as well as clipping.
#[test]
fn live_gorge() {
    let mut mesh = Movers::default();
    let mut failures = 0;
    for species in (0..=u8::MAX).filter_map(Species::from_u8) {
        let mut world = gorge();
        let swims = matches!(species, Species::Olm | Species::Blindfish);
        for x in 0..2 {
            for z in -6..=6 {
                for y in 151..=156 {
                    // A roof makes a house and would kill night walkers in six seconds.
                    if z == -6 || z == 6 || (y == 156 && species == Species::Bat) {
                        world.set_block(x, y, z, block::STONE);
                    } else if swims {
                        world.set_block(x, y, z, block::WATER);
                    }
                }
            }
        }
        let mut life = life::Life::new(73);
        let y = if species.is_adrift() { 152.5 } else { 151.0 };
        let animal = life.add(species, [0.4, y, 0.5]);
        animal.master = 1;
        animal.ahead = [-1.0, 0.0, 0.0];
        let id = animal.id;
        let mut bad = 0;
        let mut distance = 0.0;
        let mut last = animal.pos;
        for frame in 0..3600 {
            let z = if frame / 300 % 2 == 0 { 4.5 } else { -3.5 };
            let person = life::Person { id: 1, pos: [1.0, 151.0, z], ahead: [0.0, 0.0, -1.0], hand: block::HAY, mortal: true };
            life.step(&world, &[person], true, 1.0 / 60.0);
            let c = life.creatures.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("{species:?} vanished at {frame}"));
            assert!(!c.is_down());
            distance += math::length(math::sub(c.pos, last));
            last = c.pos;
            if frame % 6 == 0 {
                #[cfg(not(before))]
                let pose = c.shown_in(&world);
                #[cfg(not(before))]
                let c = pose.as_ref();
                mesh.eye = math::add(c.pos, [0.0, 1.0, 2.0]);
                let depth = overlap(&mut mesh, c, frame * 1000 / 60);
                let end = mesh.vertices.chunks_exact(10).any(|v| (151.0..156.0).contains(&v[1]) && (v[2] < -5.0001 || v[2] > 6.0001));
                bad += (depth > 0.0001 || end) as usize;
            }
        }
        println!("{species:?} live clipped {bad}/600, travel {distance:.3}");
        failures += bad;
    }
    assert_eq!(failures, 0);
}
