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
    #[cfg(not(before))]
    pub(crate) mod stance;
    #[cfg(not(before))]
    mod support;
    #[cfg(not(before))]
    mod finishes;
    #[cfg(not(before))]
    mod stag;
    #[cfg(not(before))]
    mod stag_live;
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
            pub(crate) grains: super::living::Grains,
            pub eye: V3,
            pub sky: crate::prints::Sky,
            pub wind: [f32; 2],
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

// Bed and rope paths stay unused. The player stands without equipment.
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
        pub fn turned(yaw: f32) -> crate::math::V3 {
            let (s, c) = crate::math::sin_cos(yaw);
            [s, 0.0, -c]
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
                    let depth = overlap(&world, &mut mesh, &c, 1000 + step * 200);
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

fn overlap(world: &World, mesh: &mut Movers, c: &Creature, now: u32) -> f32 {
    mesh.vertices.clear();
    mesh.grains.clear();
    #[cfg(not(before))]
    mesh.walker(world, c, now);
    #[cfg(before)]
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
                let depth = overlap(&world, &mut mesh, &c, frame * 1000 / 60);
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
                let depth = overlap(&world, &mut mesh, c, frame * 1000 / 60);
                let end = mesh.vertices.chunks_exact(10).any(|v| (151.0..156.0).contains(&v[1]) && (v[2] < -5.0001 || v[2] > 6.0001));
                bad += (depth > 0.0001 || end) as usize;
            }
        }
        println!("{species:?} live clipped {bad}/600, travel {distance:.3}");
        failures += bad;
    }
    assert_eq!(failures, 0);
}

/// Sample each foot independently. A single minimum could hide a floating
/// uphill foot. Identify the feet on the flat mesh before applying the slope.
#[test]
fn resting_feet_on_slopes() {
    let origin = [1.25, 151.0, -0.75];
    let mut mesh = Movers::default();
    mesh.eye = math::add(origin, [0.0, 1.5, 2.0]);
    let check = |label: &str, flat: &[f32], hip: Option<f32>, feet: usize, size: f32| {
        assert!(!flat.is_empty() && flat.len() % 30 == 0);
        let mut sole = vec![f32::INFINITY; feet];
        let foot = |v: &[f32]| {
            let z = (v[2] - origin[2]) / size;
            let row = match feet {
                8 => [-0.38, 0.0, 0.26].iter().filter(|&&edge| z > edge).count(),
                4 => usize::from(z > 0.0),
                _ => 0,
            };
            2 * row + usize::from(v[0] > origin[0])
        };
        let mut top = 0.0_f32;
        for v in flat.chunks_exact(10) {
            let y = v[1] - origin[1];
            top = top.max(y);
            let i = foot(v);
            sole[i] = sole[i].min(y);
        }
        assert!(sole.iter().all(|h| h.abs() < 0.02), "{label} soles {sole:?}");
        let mut worst = 0.0_f32;
        let mut absolute = 0.0_f32;
        for degrees in [-40_f32, -25., -10., 10., 25., 40.] {
            let slope = degrees.to_radians().tan();
            for [dx, dz] in [[slope, 0.0], [0.0, slope]] {
                let height = |x: f32, z: f32| origin[1] + dx * (x - origin[0]) + dz * (z - origin[2]);
                #[cfg(before)]
                let fitted = flat;
                #[cfg(not(before))]
                let fitted = {
                    let mut vertices = flat.to_vec();
                    render::stance::fit(&mut vertices, origin, hip, &height);
                    vertices
                };
                let mut gaps = vec![f32::INFINITY; feet];
                let mut high = 0.0_f32;
                for (v, p) in flat.chunks_exact(10).zip(fitted.chunks_exact(10)) {
                    assert!(p.iter().all(|n| n.is_finite()), "{label}");
                    // Animals follow the surface normal, bipeds stay upright.
                    let h = if let Some(pivot) = hip.filter(|_| !cfg!(before)) {
                        (p[1] - height(p[0], p[2]) - pivot) * degrees.to_radians().cos() + pivot
                    } else { p[1] - origin[1] };
                    high = high.max(h);
                    let i = foot(v);
                    if v[1] - origin[1] <= sole[i] + 0.015 * size {
                        gaps[i] = gaps[i].min(p[1] - height(p[0], p[2]));
                    }
                }
                assert!((0.98 * top..1.02 * top).contains(&high), "{label} height {top} -> {high}");
                for (gap, base) in gaps.iter().zip(&sole) {
                    worst = worst.max((gap - base).abs());
                    absolute = absolute.max(gap.abs());
                }
            }
        }
        println!("{label} {feet} feet, max gap {absolute:.5} m, worst change {worst:.5} m");
        usize::from(worst > 0.01 * size || absolute > 0.005)
    };
    let mut failures = 0;
    for species in (0..=u8::MAX).filter_map(Species::from_u8) {
        // Desert creatures use their own floor samples in beasts/sun.rs.
        if species.is_adrift() || species.is_desert() {
            continue;
        }
        let human = !species.is_animal();
        let feet = match species {
            Species::Spider => 8,
            Species::Hen => 2,
            _ if human => 2,
            _ => 4,
        };
        for young in [false, true] {
            if human && young {
                continue;
            }
            let mut c = Creature::shown(1, species, origin);
            c.grounded = true;
            c.still = 1.0;
            c.ahead = [0.0, 0.0, -1.0];
            c.farm.genes.female = true;
            c.farm.young = if young { life::farm::YOUNG } else { 0.0 };
            c.nature.stage = if species == Species::Spider && !young { life::spider::MOST } else { 0 };
            if species == Species::Hen {
                // Both toes down between beats.
                c.stride = std::f32::consts::FRAC_PI_2 * c.growth() / (4.2 * 1.4);
            }
            mesh.vertices.clear();
            mesh.creature(&c, 1000);
            let label = format!("{species:?} size {}", c.growth());
            failures += check(&label, &mesh.vertices, (!human).then(|| c.size().1 * 0.55), feet, c.growth());
        }
    }
    let player = session::Shown {
        id: 2, pos: origin, yaw: 0.0, pitch: 0.0, stride: 0.0, gear: survival::Outfit::None,
    };
    mesh.vertices.clear();
    mesh.person(&player, 0.0, false, 1000);
    failures += check("player", &mesh.vertices, None, 2, 1.0);
    assert_eq!(failures, 0);
}

/// Over each 50 ms interval at least one foot must remain planted. Track the
/// front edge of each grounded sole in world space, allowing support to change.
#[test]
fn planted_feet_while_walking() {
    const STEP: f32 = 0.49 / 20.0;
    const WARM: u32 = 10;
    const FRAMES: u32 = 98; // 2.401 m after the animation has reached full swing.
    const TOL: f32 = 0.002;
    let mut failures = 0;
    let t = 40f32.to_radians().tan();
    for (dx, dz) in [(0.,0.), (t,0.), (0.,t), (0.,-t)] {
        for species in [Species::Villager, Species::Woolly] {
            let mut mesh = Movers::default();
            mesh.eye = [0.0, 152.5, 2.0];
            let mut c = Creature::shown(1, species, [0.0, 151.0, 0.0]);
            c.grounded = true;
            c.still = 0.0;
            c.ahead = [0.0, 0.0, -1.0];
            c.farm.genes.female = true;
            let mut previous = [None::<[f32; 2]>; 4];
            let mut worst = 0.0_f32;
            let mut lost = 0;
            let mut slides = 0;
            for frame in 0..=WARM + FRAMES {
                if frame > 0 {
                    let old = c.pos[2];
                    c.pos[2] -= STEP;
                    c.stride += math::sqrt((c.pos[2] - old).powi(2));
                }
                c.pos[1] = 151. + c.pos[0] * dx + c.pos[2] * dz;
                mesh.vertices.clear();
                mesh.creature(&c, 1000 + frame * 50);
                if frame < WARM {
                    continue;
                }
                let height = |x: f32, z: f32| 151. + x * dx + z * dz;
                #[cfg(not(before))]
                render::stance::fit(&mut mesh.vertices, c.pos, species.is_animal().then(|| c.size().1 * 0.55), &height);
                let mut feet = [None::<[f32; 2]>; 4];
                let mut lowest = f32::INFINITY;
                for v in mesh.vertices.chunks_exact(10) {
                    let h = v[1] - height(v[0],v[2]);
                    lowest = lowest.min(h);
                    if h.abs() <= TOL {
                        let rear = species == Species::Woolly && v[2] > c.pos[2];
                        let foot = &mut feet[2 * usize::from(rear) + usize::from(v[0] > c.pos[0])];
                        if foot.is_none_or(|[_, z]| v[2] < z) {
                            *foot = Some([v[0], v[2]]);
                        }
                    }
                }
                worst = worst.max(lowest.abs());
                if frame > WARM {
                    let slip = feet.iter().zip(previous).filter_map(|(p, q)| {
                        let [x, z] = (*p)?;
                        let [a, b] = q?;
                        Some((x - a).hypot(z - b))
                    }).fold(f32::INFINITY, f32::min);
                    if !slip.is_finite() {
                        lost += 1;
                    } else if slip > TOL {
                        slides += 1;
                    }
                }
                previous = feet;
            }
            println!("{species:?} grade {dx} {dz} worst ground error {worst:.5} m, no common support {lost}/{FRAMES}, sliding {slides}/{FRAMES}");
            failures += lost + slides + usize::from(worst > TOL);
        }
    }
    assert_eq!(failures, 0);
}

/// A pause can end anywhere in the gait cycle. Compare foot geometry before
/// and after the first short step rather than just the creature's origin.
#[cfg(not(before))]
#[test]
fn no_full_stride_in_one_frame() {
    let world = gorge();
    for species in [Species::Woolly, Species::Deer, Species::Villager] {
        let mut mesh = Movers::default();
        mesh.eye = [1., 152., 3.];
        let mut c = Creature::shown(8, species, [1., 151., 0.]);
        c.ahead = [0., 0., -1.];
        c.grounded = true;
        c.still = 1.;
        c.stride = 0.816;
        let mut legs = |c: &Creature, now| {
            mesh.vertices.clear();
            mesh.grains.clear();
            mesh.walker(&world, c, now);
            mesh.vertices.chunks_exact(10).map(|p| [p[0],p[1],p[2]]).collect::<Vec<_>>()
        };
        let a = legs(&c, 1000);
        c.still = 0.;
        c.stride += 0.01;
        c.pos[2] -= 0.01;
        let b = legs(&c, 1050);
        let shift = a.iter().zip(&b).filter(|(p,_)| p[1] < 151.1)
            .map(|(p,q)| math::length(math::sub(*p,*q))).fold(0.0f32, f32::max);
        println!("{species:?} restart {shift:.5} m");
        assert!(shift > 0. && shift < 0.14);
    }
}
