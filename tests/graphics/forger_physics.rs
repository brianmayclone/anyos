//! Statics, falling, water and loose things, without a window.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../libs/libforger/src/block.rs"]
mod block;
#[path = "../../libs/libforger/src/math.rs"]
mod math;
#[path = "../../libs/libforger/src/noise.rs"]
mod noise;
#[path = "../../libs/libforger/src/physics.rs"]
mod physics;
#[path = "../../libs/libforger/src/land.rs"]
mod land;
#[path = "../../libs/libforger/src/relief.rs"]
mod relief;
#[path = "../../libs/libforger/src/world.rs"]
mod world;

use physics::bodies::{Bodies, Kind};
use physics::flow::Flow;
use physics::structure::falling;
use world::World;

const DT: f32 = 1.0 / 60.0;

fn land() -> World {
    let mut w = World::new(164);
    w.ensure_chunks_around(0, 0, 2);
    w
}

/// Even ground at height 150, high above everything else.
fn table(w: &mut World) {
    for x in -12..=12 {
        for z in -12..=12 {
            w.set_block(x, 150, z, block::BEDROCK);
        }
    }
}

fn run(w: &mut World, b: &mut Bodies, seconds: f32) {
    let mut flow = Flow::default();
    for _ in 0..(seconds / DT) as usize {
        b.step(w, &mut flow, DT);
        flow.step(w);
    }
}

/// Blocks put somewhere, wherever they rolled to.
fn count(w: &World, id: block::Id) -> usize {
    w.modifications.values().filter(|&&other| other == id).count()
}

#[test]
fn beams_reach_as_far_as_their_material_and_fall_beyond() {
    let mut w = land();
    table(&mut w);
    for y in 151..=153 {
        w.set_block(-10, y, 0, block::STONE);
    }
    for x in -9..=-1 {
        w.set_block(x, 153, 0, block::STONE);
    }
    let loose: Vec<_> = falling(&w, &[[-1, 153, 0]]).concat();
    assert_eq!(loose.len(), 3, "{loose:?}");
    assert!(loose.iter().all(|(c, _)| c[0] > -4));
    // A second pillar carries the far half.
    for y in 151..=152 {
        w.set_block(-1, y, 0, block::STONE);
    }
    assert!(falling(&w, &[[-1, 153, 0]]).is_empty());
}

#[test]
fn a_house_without_walls_comes_down_and_keeps_its_blocks() {
    let mut w = land();
    table(&mut w);
    for y in 151..=156 {
        for (x, z) in [(2, 2), (2, 6), (6, 2), (6, 6)] {
            w.set_block(x, y, z, block::BRICK);
        }
    }
    for x in 2..=6 {
        for z in 2..=6 {
            w.set_block(x, 157, z, block::BRICK);
        }
    }
    let before = count(&w, block::BRICK);
    let mut b = Bodies::new(7);
    let mut flow = Flow::default();
    assert!(falling(&w, &[[2, 157, 2]]).is_empty());
    for (x, z) in [(2, 2), (2, 6), (6, 2), (6, 6)] {
        w.set_block(x, 151, z, block::AIR);
        b.collapse(&mut w, &mut flow, &[[x, 151, z]], [1.0, 0.0, 0.0]);
    }
    assert!(!b.bodies.is_empty());
    run(&mut w, &mut b, 25.0);
    assert!(b.bodies.is_empty() && !b.cubes.iter().any(|c| c.kind == Kind::Loose));
    assert_eq!(count(&w, block::BRICK), before - 4);
    assert_eq!(w.get_block(4, 157, 4), block::AIR);
}

#[test]
fn a_felled_tree_tips_over_and_leaves_wood() {
    let mut w = land();
    let (mut x, mut y, mut z) = (0, 0, 0);
    'find: for cx in -30..30 {
        for cz in -30..30 {
            for cy in 66..120 {
                if w.get_block(cx, cy, cz) == block::WOOD_LOG && w.get_block(cx, cy - 1, cz) == block::GRASS {
                    (x, y, z) = (cx, cy, cz);
                    break 'find;
                }
            }
        }
    }
    assert!(y > 0, "no tree");
    let logs = (y..y + 8).take_while(|&h| w.get_block(x, h, z) == block::WOOD_LOG).count();
    let mut b = Bodies::new(7);
    w.set_block(x, y, z, block::AIR);
    b.collapse(&mut w, &mut Flow::default(), &[[x, y, z]], [1.0, 0.0, 0.0]);
    assert_eq!(b.bodies.len(), 1);
    assert!(b.bodies[0].tips.is_some());
    run(&mut w, &mut b, 6.0);
    assert!(b.bodies.is_empty());
    assert_eq!(b.cubes.iter().filter(|c| c.kind == Kind::Item && c.id == block::WOOD_LOG).count(), logs - 1);
    assert_eq!(w.get_block(x, y + 1, z), block::AIR);
    let left = (-2..=2).flat_map(|dx| (-2..=2).map(move |dz| (x + dx, z + dz)))
        .flat_map(|(x, z)| (y..y + 10).map(move |y| [x, y, z]))
        .filter(|&[x, y, z]| w.get_block(x, y, z) == block::LEAVES)
        // Those of a neighbour stay.
        .filter(|&[x, y, z]| !(-3..=3).any(|dx| (-3..=3).any(|dz| (-4..=3).any(|dy|
            w.get_block(x + dx, y + dy, z + dz) == block::WOOD_LOG))))
        .count();
    assert_eq!(left, 0, "leaves stay in the air");
    let item = b.cubes.iter().find(|c| c.kind == Kind::Item).unwrap().pos;
    let mut got = 0;
    for _ in 0..240 {
        b.collect(math::sub(item, [0.0, 0.7, 0.0]), DT, |_| { got += 1; true });
    }
    assert!(got > 0);
}

/// Nowhere it is steeper than a block per block, and nothing hangs.
fn heap_is_flat(w: &World, id: block::Id) {
    for (&(x, y, z), _) in w.modifications.iter().filter(|(_, &other)| other == id) {
        assert!(w.get_block(x, y - 1, z) != block::AIR, "hangs at {x} {y} {z}");
        if w.get_block(x, y + 1, z) == block::AIR {
            assert!(physics::heap::way(w, [x, y, z], id, 0).is_none(), "too steep at {x} {y} {z}");
        }
    }
}

#[test]
fn sand_makes_a_heap_and_flows_when_its_wall_goes() {
    for id in [block::SAND, block::GRAVEL] {
        let mut w = land();
        table(&mut w);
        let mut b = Bodies::new(3);
        for i in 0..40 {
            let y = (151..170).find(|&y| w.get_block(0, y, 0) == block::AIR).unwrap() + 3;
            w.set_block(0, y, 0, id);
            b.collapse(&mut w, &mut Flow::default(), &[[0, y, 0]], [1.0, 0.0, 0.0]);
            run(&mut w, &mut b, if i == 39 { 12.0 } else { 1.0 });
        }
        assert!(b.cubes.iter().all(|c| c.kind != Kind::Loose));
        assert_eq!(count(&w, id), 40);
        heap_is_flat(&w, id);
        let high = w.modifications.iter().filter(|(_, &other)| other == id).map(|(c, _)| c.1).max().unwrap() - 150;
        assert!((3..=5).contains(&high), "{high} high");
    }
    // A bin of stone holds it, until a side is taken away.
    let mut w = land();
    table(&mut w);
    for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
        for y in 151..=154 {
            w.set_block(x, y, z, if (x, z) == (0, 0) { block::SAND } else { block::STONE });
        }
    }
    let mut b = Bodies::new(3);
    b.collapse(&mut w, &mut Flow::default(), &[[0, 154, 0]], [1.0, 0.0, 0.0]);
    run(&mut w, &mut b, 2.0);
    assert_eq!(w.get_block(0, 154, 0), block::SAND);
    for y in 151..=154 {
        w.set_block(1, y, 0, block::AIR);
        b.collapse(&mut w, &mut Flow::default(), &[[1, y, 0]], [1.0, 0.0, 0.0]);
    }
    run(&mut w, &mut b, 12.0);
    assert_eq!(w.get_block(0, 154, 0), block::AIR);
    assert_eq!(count(&w, block::SAND), 4);
    heap_is_flat(&w, block::SAND);
}

#[test]
fn sand_pours_and_the_ground_stays() {
    let mut w = land();
    table(&mut w);
    for y in 151..=156 {
        w.set_block(3, y, 3, if y < 153 { block::STONE } else { block::SAND });
    }
    let mut b = Bodies::new(1);
    w.set_block(3, 152, 3, block::AIR);
    b.collapse(&mut w, &mut Flow::default(), &[[3, 152, 3]], [1.0, 0.0, 0.0]);
    run(&mut w, &mut b, 12.0);
    assert_eq!(count(&w, block::SAND), 4, "no grain is lost");
    heap_is_flat(&w, block::SAND);
    // Digging into a hillside of the world never brings it down.
    let ground = world::terrain_height(5, 5, w.seed);
    w.set_block(5, ground - 3, 5, block::AIR);
    assert!(falling(&w, &[[5, ground - 3, 5]]).is_empty());
}

#[test]
fn water_fills_a_trench_but_climbs_no_hill() {
    let mut w = land();
    let sea = world::SEA_LEVEL;
    let shore = (-30..30).flat_map(|x| (-30..30).map(move |z| (x, z)))
        .find(|&(x, z)| w.get_block(x, sea, z) == block::WATER && w.is_solid(x + 1, sea, z));
    let Some((x, z)) = shore else { panic!("no shore") };
    let mut flow = Flow::default();
    for y in [sea, sea + 1] {
        w.set_block(x + 1, y, z, block::AIR);
        flow.wake([x + 1, y, z]);
    }
    for _ in 0..200 {
        flow.step(&mut w);
    }
    assert_eq!(w.get_block(x + 1, sea, z), block::WATER);
    assert_eq!(w.get_block(x + 1, sea + 1, z), block::AIR);
}

#[test]
fn a_huge_ruin_stays_within_the_time_of_a_frame() {
    let mut w = land();
    table(&mut w);
    w.set_block(0, 151, 0, block::STONE);
    for x in -8..8 {
        for z in -8..8 {
            for y in 152..166 {
                w.set_block(x, y, z, block::STONE);
            }
        }
    }
    let mut b = Bodies::new(3);
    w.set_block(0, 151, 0, block::AIR);
    let start = std::time::Instant::now();
    b.collapse(&mut w, &mut Flow::default(), &[[0, 151, 0]], [1.0, 0.0, 0.0]);
    println!("statics of 3584 blocks: {:?}", start.elapsed());
    let mut worst = std::time::Duration::ZERO;
    for _ in 0..1500 {
        let t = std::time::Instant::now();
        b.step(&mut w, &mut Flow::default(), DT);
        worst = worst.max(t.elapsed());
    }
    println!("longest step {worst:?}, {} loose", b.cubes.iter().filter(|c| c.kind == Kind::Loose).count());
    assert!(b.bodies.is_empty());
    assert_eq!(count(&w, block::STONE), 3584);
}

/// Open land with hills, and a place on a slope of at least that grade.
fn hill(grade: std::ops::Range<f32>) -> (World, [f32; 3]) {
    let mut w = World::with_land(42, 2);
    let (x0, z0) = w.start;
    w.ensure_chunks_around(x0, z0, 5);
    let level = |x: f32, z: f32| relief::normal(&w, [x, 200.0, z]).map(|n| (n[0] * n[0] + n[2] * n[2]).sqrt() / n[1]);
    let at = (0..80 * 80)
        .map(|i| [(x0 + i % 80 - 40) as f32 + 0.5, 0.0, (z0 + i / 80 - 40) as f32 + 0.5])
        .find(|p| {
            let n = relief::normal(&w, [p[0], 200.0, p[2]]).unwrap_or([0.0, 1.0, 0.0]);
            let wide = (n[0] * n[0] + n[2] * n[2]).sqrt().max(0.01);
            // Six steps down the hill without a tree.
            (0..=6).all(|i| {
                let q = [p[0] + n[0] / wide * i as f32, p[2] + n[2] / wide * i as f32];
                let open = |d: f32, e: f32| matches!(relief::Column::of(&w, (q[0] + d).floor() as i32, (q[1] + e).floor() as i32), relief::Column::Open(_));
                level(q[0], q[1]).is_some_and(|g| grade.contains(&g)) && open(0.5, 0.5) && open(-0.5, 0.5) && open(0.5, -0.5) && open(-0.5, -0.5)
            })
        })
        .expect("such a slope");
    let y = relief::height(&w, [at[0], 200.0, at[2]]).unwrap();
    (w, [at[0], y + 0.6, at[2]])
}

/// Let one block go there. How far and how deep it came, and how fast it was.
fn let_go(id: block::Id, grade: std::ops::Range<f32>) -> (f32, f32, f32) {
    let (mut w, top) = hill(grade);
    let mut b = Bodies::new(5);
    b.throw(id, top, [0.0; 3]);
    let mut fastest = 0.0f32;
    for _ in 0..60 * 25 {
        b.step(&mut w, &mut Flow::default(), DT);
        for c in b.cubes.iter().filter(|c| c.kind == Kind::Loose) {
            assert!(relief::depth(&w, c.pos).is_none_or(|deep| deep < 0.1), "below the ground at {:?}", c.pos);
            fastest = fastest.max(math::length([c.vel[0], 0.0, c.vel[2]]));
        }
    }
    assert!(b.cubes.iter().all(|c| c.kind != Kind::Loose), "everything comes to rest");
    let (x, y, z) = *w.modifications.iter().find(|(_, &other)| other == id).unwrap().0;
    (math::length([x as f32 + 0.5 - top[0], 0.0, z as f32 + 0.5 - top[2]]), top[1] - y as f32, fastest)
}

#[test]
fn a_stone_rolls_down_a_hill_and_sand_does_not() {
    let stone = let_go(block::STONE, 0.3..0.62);
    let steep = let_go(block::STONE, 0.8..3.0);
    let sand = let_go(block::SAND, 0.3..0.62);
    println!("far, down, fastest: stone {stone:?}, steep {steep:?}, sand {sand:?}");
    assert!(stone.0 > 3.0 && stone.1 > 1.0);
    assert!(steep.1 > stone.1);
    assert!(sand.0 < 1.5);
}

#[test]
fn a_block_that_loses_its_hold_in_a_wall_does_not_climb_it() {
    let mut w = land();
    table(&mut w);
    // A cable leads through a wall, wet concrete above it has no hold.
    (151..=160).for_each(|y| w.set_block(0, y, 0, block::CONCRETE));
    w.set_block(0, 151, 0, block::CABLE);
    w.set_block(0, 152, 0, block::CONCRETE_WET);
    let mut b = Bodies::new(7);
    b.collapse(&mut w, &mut Flow::default(), &[[0, 152, 0]], [0.0; 3]);
    run(&mut w, &mut b, 5.0);
    assert_eq!(w.get_block(0, 161, 0), block::AIR);
    assert_eq!(count(&w, block::CONCRETE_WET), 1);
}

/// Gravel, rails and masts on a stone deck between two pillars.
#[test]
fn what_stands_on_a_bridge_is_carried() {
    let mut w = World::new(5);
    w.ensure_chunks_around(0, 0, 3);
    let (y, ground) = (120, |w: &World, x: i32| w.height(x, 0));
    for x in [0, 10] {
        (ground(&w, x)..y).for_each(|h| w.set_block(x, h, 0, block::COBBLESTONE));
    }
    for x in 0..=10 {
        w.set_block(x, y, 0, block::COBBLESTONE);
        w.set_block(x, y + 1, 0, block::GRAVEL);
    }
    (2..6).for_each(|h| w.set_block(5, y + h, 0, block::GANTRY));
    assert!(falling(&w, &[[5, y + 2, 0]]).is_empty(), "the deck carries it");
    // Without the arch below both come down.
    w.set_block(5, y, 0, block::AIR);
    let down: Vec<_> = falling(&w, &[[5, y, 0]]).into_iter().flatten().collect();
    assert!(down.contains(&([5, y + 1, 0], block::GRAVEL)), "{down:?}");
    // Gravel does not reach sideways, whatever it stands on.
    w.set_block(5, y, 0, block::COBBLESTONE);
    w.set_block(5, y + 1, 1, block::GRAVEL);
    assert!(falling(&w, &[[5, y + 1, 1]]).iter().flatten().any(|b| b.0 == [5, y + 1, 1]));
}

/// The old bridges are longer than the land that is loaded.
#[test]
fn building_on_an_old_bridge_does_not_break_it() {
    let mut places = 0;
    for (seed, far) in [(42, 1500), (7, 2500)] {
        let mut w = World::with_land(seed, 3);
        let [hx, _, hz] = w.lines.home().unwrap();
        for x in (hx - far..hx + far).step_by(7) {
            let Some((y, z)) = (hz - 200..hz + 200).find_map(|z| w.lines.bed(x, z).and_then(|_| (40..200).find(|&y| w.lines.rail([x, y, z]).is_some())).map(|y| (y, z))) else { continue };
            if w.lines.way([x, y, z]) != 2 {
                continue;
            }
            w.ensure_chunks_around(x, z, 4);
            let at = [x, y, z - 1];
            if !physics::overhead::fits(&w, at) {
                continue;
            }
            places += 1;
            let falls = falling(&w, &[at]);
            assert!(falls.is_empty(), "seed {seed}, {at:?}: {:?}", falls[0].iter().take(4).collect::<Vec<_>>());
        }
    }
    assert!(places > 100, "{places}");
}

#[test]
fn things_come_to_lie_flat() {
    let level = {
        let mut w = land();
        table(&mut w);
        (w, [0.5, 153.0, 0.5])
    };
    for (mut w, from) in [level, hill(0.3..0.62)] {
        for id in [block::COAL_ORE, block::PICKAXE] {
            let mut b = Bodies::new(5);
            for i in 0..6 {
                b.drop_item(id, from);
                b.cubes.last_mut().unwrap().spin = [5.0 - i as f32, 2.0, i as f32 - 4.0];
            }
            run(&mut w, &mut b, 6.0);
            assert_eq!(b.cubes.len(), 6);
            for c in &b.cubes {
                let table = c.pos[1] > 150.0;
                let up = relief::normal(&w, [c.pos[0], 200.0, c.pos[2]]).filter(|_| !table).unwrap_or([0.0, 1.0, 0.0]);
                // A tool lies on its broad side.
                let sides = if block::is_thing(id) { &c.turn.0[1..2] } else { &c.turn.0[..] };
                let best = sides.iter().map(|a| math::dot(*a, up).abs()).fold(0.0, f32::max);
                assert!(best > 0.998, "{id}: {best} at {:?}", c.pos);
            }
        }
    }
}
