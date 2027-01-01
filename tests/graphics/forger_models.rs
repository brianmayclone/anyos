//! Exercise the real figure meshes without a window or a graphics driver.
//! rustc --edition 2021 -O --test tests/graphics/forger_models.rs
#![allow(dead_code)]
extern crate alloc;
mod mesh {
    pub const FLOATS_PER_VERTEX: usize = 10;
}
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../apps/forger/src/textures.rs"]
mod textures;

#[path = "../../apps/forger/src/render"]
mod render {
    mod detail;
    mod finishes;
    mod flesh;
    mod living;
    mod portrait;
    mod skin;
    mod stag;
    mod stance;
    mod tailor;

    // Only the fields used to construct the figure, including the real ring cache.
    mod movers {
        #[derive(Default)]
        pub struct Movers {
            pub(super) grains: super::living::Grains,
            pub vertices: Vec<f32>,
            pub eye: crate::math::V3,
            pub(super) skin: super::skin::Skin,
        }
    }

    use crate::math::{Turn, V3};
    use movers::Movers;
    use skin::Stand;
    use stance::Ground;

    fn check(name: &str, low: V3, high: V3) {
        let mut m = Movers::default();
        let mut previous = [0; 240];
        let mut failures = Vec::new();
        for (sides, distance) in [(5, 50.0), (8, 16.0), (12, 4.0)] {
            m.eye = [0.0, 1.5, -distance];
            let stand = Stand { pos: [0.0; 3], turn: Turn::facing([0.0, 0.0, -1.0]), size: 1.0, hurt: false, sides };
            let ground = Ground::sample(&stand, &|_: f32, _: f32| 0.0);
            let mut min = [f32::INFINITY; 3];
            let mut max = [f32::NEG_INFINITY; 3];
            let mut stride = 0.0;
            let mut saw_eyes = false;
            let mut foot = (f32::INFINITY, f32::NEG_INFINITY);
            for (frame, last) in previous.iter_mut().enumerate() {
                let seconds = frame as f32 / 20.0;
                // Two walks with a pause to graze. Include partial transitions.
                let walking = ((seconds - 6.0).abs() - 1.5).clamp(0.0, 1.0);
                stride += walking * 0.085;
                let wet = frame as f32 / 239.0;
                let wind = 0.5 + 0.5 * (seconds * 2.4).sin();
                m.vertices.clear();
                m.grains.clear();
                if name == "tailor" {
                    let mood = (seconds * 1.8).cos();
                    let mouth = 0.5 + 0.5 * (seconds * 11.0).sin();
                    m.tailor(&stand, seconds, stride, walking, mood, [mouth, (seconds * 4.0).sin()], wet, wind, &ground);
                } else {
                    m.stag(&stand, seconds, stride, walking, 1.0 - walking, wet, wind, &ground);
                }

                let data = &m.vertices;
                let corners = data.len() / 10;
                assert_eq!(m.grains.coat, None);
                assert_eq!(m.grains.parts, [(0, corners)]);
                assert_eq!(m.grains.list.len(), corners * living::GRAIN);
                assert!(!m.grains.tufts.is_empty());
                let mut materials = 0u32;
                for g in m.grains.list.chunks_exact(living::GRAIN) {
                    assert!(g.iter().all(|n| n.is_finite()));
                    assert!(g[4..7].iter().all(|v| (0.0..=1.0).contains(v)));
                    materials |= 1 << g[3] as u32;
                }
                // During a blink the human eyelids may cover both eyes.
                let eyes = 1 << living::Matter::Eye as u32;
                saw_eyes |= materials & eyes != 0;
                if name == "stag" {
                    assert_eq!(materials, 0b111110);
                } else {
                    assert_eq!(materials | eyes, 0b11110);
                }
                let triangles = data.len() / 30;
                assert_eq!(data.len() % 30, 0, "{name} sides={sides} frame={frame}");
                assert!(triangles > *last, "{name} sides={sides} frame={frame}: {triangles} vs {last}");
                *last = triangles;
                assert!(data.iter().all(|n| n.is_finite()), "{name} sides={sides} frame={frame}");
                // Track the leading foot during full strides. UV or normal changes
                // alone cannot pass this check, even when mesh topology varies.
                let mut front = f32::INFINITY;
                for v in data.chunks_exact(10) {
                    for k in 0..3 {
                        min[k] = min[k].min(v[k]);
                        max[k] = max[k].max(v[k]);
                    }
                    if v[1] < 0.30 {
                        front = front.min(v[2]);
                    }
                }
                if walking == 1.0 {
                    assert!(front.is_finite(), "{name} sides={sides} frame={frame}: no feet");
                    foot = (foot.0.min(front), foot.1.max(front));
                }
            }
            assert!(saw_eyes, "{name} sides={sides}: eyes never visible");
            let least = previous.iter().min().unwrap();
            let most = previous.iter().max().unwrap();
            let travel = foot.1 - foot.0;
            println!("{name} sides={sides} frames=240 triangles={least}..{most} min={min:.5?} max={max:.5?} foot={travel:.5}");
            for k in 0..3 {
                if min[k] < low[k] || max[k] > high[k] {
                    failures.push(format!("sides={sides} axis={k}: {}..{} outside {}..{}", min[k], max[k], low[k], high[k]));
                }
            }
            if travel < 0.01 {
                failures.push(format!("sides={sides}: foot travel {travel}"));
            }
        }
        assert!(failures.is_empty(), "{name}: {failures:?}");
    }

    #[test]
    fn planted_feet_follow_slopes() {
        use crate::math::{dot, sub};

        let mut m = Movers::default();
        let mut worst = 0.0f32;
        // A quarter turn and a nonzero origin distinguish local and world axes.
        for sides in [5, 8, 12] {
            let on = Stand { pos: [7.0, 3.0, -5.0], turn: Turn::facing([1.0, 0.0, 0.0]), size: 1.0, hurt: false, sides };
            m.eye = [10.0, 4.5, -5.0];
            for axis in [0, 2] {
                for degrees in [-40.0f32, -25.0, -10.0, 10.0, 25.0, 40.0] {
                    let slope = degrees.to_radians().tan();
                    let plane = |x: f32, z: f32| {
                        let local = dot([x - on.pos[0], 0.0, z - on.pos[2]], on.turn.0[axis]);
                        on.pos[1] + local * slope
                    };
                    let ground = Ground::sample(&on, &plane);
                    assert!((ground.grade[axis / 2] - slope).abs() < 0.0001);
                    assert!(ground.grade[1 - axis / 2].abs() < 0.0001);
                    let body = ground.back(&on, 0.9);
                    // The ribcage inclines around its own centre. Rotating
                    // about the hoof line shifts it sideways by up to 58 cm.
                    let centre = crate::math::add(body.pos, body.turn.apply([0.0, 0.9, 0.0]));
                    assert!(crate::math::length(sub(centre, [7.0, 3.9, -5.0])) < 0.00001);
                    let up = body.turn.0[1];
                    assert!((up[1] - degrees.to_radians().cos()).abs() < 0.0001);
                    assert!((dot(up, on.turn.0[axis]) + slope * up[1]).abs() < 0.0001);
                    for (name, feet, graze, turf, depth) in [
                        ("tailor", 2, 0.0, true, 0.0),
                        ("stag", 4, 0.0, true, 0.0),
                        ("stag", 4, 1.0, false, 0.0),
                        ("stag", 4, 0.5, true, 0.010),
                        ("stag", 4, 1.0, true, 0.020),
                    ] {
                        let mut ground = Ground::sample(&on, &plane);
                        ground.turf = turf;
                        m.vertices.clear();
                        m.grains.clear();
                        let tone = if feet == 2 {
                            m.tailor(&on, 1.0, 0.0, 0.0, 0.0, [0.0; 2], 0.0, 0.0, &ground);
                            [0.14, 0.09, 0.06] // finishes::SOLE
                        } else {
                            m.stag(&on, 1.0, 0.0, 0.0, graze, 0.0, 0.0, &ground);
                            [0.12, 0.08, 0.06] // finishes::HORN
                        };
                        let mut gaps = [f32::INFINITY; 4];
                        assert_eq!(m.grains.list.len(), m.vertices.len() / 10 * living::GRAIN);
                        for (v, g) in m.vertices.chunks_exact(10).zip(m.grains.list.chunks_exact(living::GRAIN)) {
                            if g[4..7] != tone {
                                continue;
                            }
                            let p = sub([v[0], v[1], v[2]], on.pos);
                            let x = dot(p, on.turn.0[0]);
                            let z = dot(p, body.turn.0[2]);
                            // The muzzle also uses horn. It lies ahead of the front hooves.
                            if feet == 4 && z < -0.55 {
                                continue;
                            }
                            let foot = (x > 0.0) as usize + 2 * (feet == 4 && z > 0.0) as usize;
                            let gap = v[1] - plane(v[0], v[2]) + depth;
                            assert!(gap.is_finite());
                            gaps[foot] = gaps[foot].min(gap);
                        }
                        for gap in &gaps[..feet] {
                            worst = worst.max(gap.abs());
                            assert!(gap.abs() < 0.001,
                                "{name} sides={sides} axis={axis} degrees={degrees} graze={graze} turf={turf} gaps={gaps:?}");
                        }
                    }
                }
            }
        }
        println!("180 poses on slopes, largest vertical contact error {worst:.6} m");
    }

    #[test]
    fn resting_stance_and_torso_lean() {
        let mut m = Movers::default();
        m.eye = [0.0, 1.5, -4.0];
        for sides in [5, 8, 12] {
            let on = Stand { pos: [0.0; 3], turn: Turn::NONE, size: 1.0, hurt: false, sides };
            for degrees in [-40.0f32, 0.0, 40.0] {
                let plane = |_: f32, z: f32| z * degrees.to_radians().tan();
                let ground = Ground::sample(&on, &plane);
                m.vertices.clear();
                m.grains.clear();
                m.tailor(&on, 1.0, 0.0, 0.0, 0.0, [0.0; 2], 0.0, 0.0, &ground);
                let mut soles = [(f32::INFINITY, f32::NEG_INFINITY); 2];
                let mut shirt = None;
                for (i, g) in m.grains.list.chunks_exact(living::GRAIN).enumerate() {
                    if g[4..7] == [0.14, 0.09, 0.06] {
                        let x = m.vertices[i * 10];
                        let (lo, hi) = &mut soles[(x > 0.0) as usize];
                        *lo = lo.min(x);
                        *hi = hi.max(x);
                    } else if g[4..7] == [0.31, 0.49, 0.36] && shirt.is_none() {
                        shirt = Some(i);
                    }
                }
                let [left, right] = soles.map(|(lo, hi)| (lo + hi) * 0.5);
                // Skin::tube begins each pair of triangles with one point on
                // the lower ring. Average a whole ring without counting the
                // seam twice. The first shirt tube is the torso, before sleeves.
                let first = shirt.expect("no shirt");
                let centre = |ring: usize| {
                    let mut z = 0.0;
                    for k in 0..sides {
                        let corner = first + (ring * sides + k) * 6;
                        let tone = corner * living::GRAIN + 4;
                        assert_eq!(m.grains.list[tone..tone + 3], [0.31, 0.49, 0.36]);
                        z += m.vertices[corner * 10 + 2];
                    }
                    z / sides as f32
                };
                let lean = centre(8) - centre(0); // chest at 1.35 m, hip at 0.825 m
                let width = right - left;
                println!("rest sides={sides} grade={degrees} degrees stance={width:.5} lean={lean:.5}");
                assert!(width >= 0.28, "stance {width}");
                if degrees == 0.0 {
                    assert!(lean.abs() < 0.01, "level lean {lean}");
                } else {
                    // Forward is -Z. Uphill moves the chest forward, downhill back.
                    assert!(lean * degrees.signum() >= 0.18, "{degrees} degrees, lean {lean}");
                }
            }
        }
    }

    #[test]
    fn mane_tapers_and_catchlights_follow_the_view() {
        let on = Stand { pos: [0.0; 3], turn: Turn::NONE, size: 1.0, hurt: false, sides: 12 };
        let mut m = Movers::default();
        let rings = [0.0, 0.135, 0.27, 0.405, 0.54].map(|y| ([0.0, y, 0.0], 0.12, 0.12));
        m.mane(&on, &rings, 0.0);
        let ring = |i: usize| {
            let g = m.grains.list.chunks_exact(living::GRAIN).find(|g| g[7] == rings[i].0[1]).unwrap();
            (g[3], g[4])
        };
        let (a, b, c) = (ring(0), ring(1), ring(2));
        assert!(a.0 < b.0 && b.0 < c.0 && a.1 > b.1 && b.1 > c.1);
        assert_eq!(a, ring(4));
        let ground = Ground::sample(&on, &|_, _| 0.0);
        let mut glints = |x| {
            m.eye = [x, 1.5, -2.0];
            m.vertices.clear();
            m.grains.clear();
            m.stag(&on, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, &ground);
            let mut range = [f32::INFINITY, f32::NEG_INFINITY];
            for (p, g) in m.vertices.chunks_exact(10).zip(m.grains.list.chunks_exact(living::GRAIN)) {
                if g[4..7] == [0.96, 0.92, 0.85] {
                    range[0] = range[0].min(p[0]);
                    range[1] = range[1].max(p[0]);
                }
            }
            assert!(range[0] < -0.07 && range[1] > 0.07);
            range
        };
        assert_ne!(glints(-1.5), glints(1.5));
    }

    #[test]
    fn lips_round_and_spread_without_moving_the_jaw() {
        let on = Stand { pos: [0.0; 3], turn: Turn::NONE, size: 1.0, hurt: false, sides: 12 };
        let draw = |mouth| {
            let mut m = Movers::default();
            m.portrait(&on, 1.0, [0.0; 2], mouth, 0.0, 0.0, 0.0);
            m.vertices.chunks_exact(10).map(|p| [p[0], p[1], p[2]]).collect::<Vec<_>>()
        };
        let round = draw([0.6, -1.0]);
        let spread = draw([0.6, 1.0]);
        assert_eq!(round.len(), spread.len());
        let mut stretch = 0.0f32;
        let mut pout = 0.0f32;
        for (r, s) in round.iter().zip(&spread) {
            if r[1] < 0.075 || r[1] > 0.140 {
                assert_eq!(r, s);
            }
            stretch = stretch.max(s[0].abs() - r[0].abs());
            pout = pout.max(s[2] - r[2]);
        }
        assert!(stretch > 0.015 && pout > 0.003);
        assert_eq!(round, draw([0.6, -2.0]));
        assert_eq!(spread, draw([0.6, 2.0]));
        assert_ne!(draw([0.0, 0.0]), draw([1.0, 0.0]));
    }

    #[test]
    fn tailor_in_motion() {
        check("tailor", [-0.42, -0.01, -0.55], [0.42, 1.94, 0.60]);
    }

    #[test]
    fn stag_in_motion() {
        check("stag", [-0.32, -0.01, -1.25], [0.32, 1.95, 0.87]);
    }
}
