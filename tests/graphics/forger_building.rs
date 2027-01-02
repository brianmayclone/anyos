//! Exercise the generated cells rather than a separate floor plan. Keep the
//! original relative coordinates so the building straddles four chunks.
use crate::{
    block,
    land::building::House,
    machines::lift::Lifts,
    physics::Cell,
    world::{Chunk, World},
};
use std::collections::{BTreeSet, VecDeque};

const STEPS: [[i32; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];

fn place(house: &House, seed: u32) -> World {
    let mut city = World::new(seed);
    for cx in -1..=0 {
        for cz in -1..=0 {
            let mut chunk = Chunk::new();
            for x in 0..16 {
                for z in 0..16 {
                    let (u, v) = (16 * cx + x, 16 * cz + z);
                    if !house.covers(u, v) {
                        continue;
                    }
                    for h in 0..=house.top() + 4 {
                        if let Some(id) = house.cell([u, h, v], seed) {
                            chunk.set(x as usize, h as usize, z as usize, id);
                        }
                    }
                }
            }
            chunk.survey();
            city.chunks.insert((cx, cz), chunk);
        }
    }
    city
}

/// A two-cell tall walker can open a door and climb one tread. Do not
/// jump over counters, use a lift, or escape via the street or a window.
/// Each accepted step works in both directions, including head clearance.
fn walk(city: &World, house: &House) -> BTreeSet<Cell> {
    let clear = |x, y, z| {
        matches!(
            block::item(city.get_block(x, y, z)),
            block::AIR | block::LADDER | block::DOOR
        )
    };
    let stands = |x, y, z| {
        let below = city.get_block(x, y - 1, z);
        block::is_solid(below)
            && !block::is_furniture(below)
            && !block::is_barrier(below)
            && clear(x, y, z)
            && clear(x, y + 1, z)
    };
    let start = [0, 1, -house.half[1]];
    assert!(stands(start[0], start[1], start[2]), "front door {house:?}");
    let mut queue = VecDeque::from([start]);
    let mut seen = BTreeSet::from([start]);
    while let Some([x, y, z]) = queue.pop_front() {
        for [dx, dz] in STEPS {
            let (a, b) = (x + dx, z + dz);
            for h in [y, y + 1, y - 1] {
                if seen.contains(&[a, h, b]) || !stands(a, h, b) {
                    continue;
                }
                if h > y && !clear(x, y + 2, z) || h < y && !clear(a, h + 2, b) {
                    continue;
                }
                seen.insert([a, h, b]);
                queue.push_back([a, h, b]);
            }
        }
    }
    seen
}

fn beside(visited: &BTreeSet<Cell>, [x, y, z]: Cell) -> bool {
    STEPS
        .iter()
        .any(|[dx, dz]| visited.contains(&[x + dx, y, z + dz]))
}

fn furniture(city: &World, house: &House, visited: &BTreeSet<Cell>) {
    let beds = house.beds();
    let counters = house.counters();
    assert!(!beds.is_empty() && !counters.is_empty(), "{house:?}");
    let mut used = BTreeSet::new();
    for bed @ [x, y, z] in beds {
        assert!(used.insert(bed));
        let foot = block::set(city.get_block(x, y, z)).expect("bed foot");
        assert!(foot.item == block::BED && !foot.second);
        let [dx, dz] = STEPS[foot.direction as usize];
        let head = block::Set {
            second: true,
            ..foot
        };
        assert_eq!(block::set(city.get_block(x + dx, y, z + dz)), Some(head));
        assert!(
            beside(visited, bed),
            "cannot reach bed {bed:?} in {house:?}"
        );
    }
    for till @ [x, y, z] in counters {
        assert!(used.insert(till));
        assert_eq!(city.get_block(x, y, z), block::TABLE);
        assert!(
            beside(visited, till),
            "cannot reach counter {till:?} in {house:?}"
        );
    }
}

fn shafts(city: &World, house: &House, visited: &BTreeSet<Cell>) {
    let mut cells = Vec::new();
    for x in -house.half[0]..=house.half[0] {
        for z in -house.half[1]..=house.half[1] {
            for y in 0..house.top() {
                if city.get_block(x, y, z) == block::LIFT {
                    cells.push([x, y, z]);
                }
            }
        }
    }
    let mut lifts = Lifts::default();
    lifts.look(city, cells);
    let mut anchors = house.lifts();
    anchors.sort_by_key(|p| p[1]);
    let expected = match house.storeys {
        1..=3 => 0,
        4..=19 => 1,
        _ => 2,
    };
    assert_eq!(anchors.len(), expected, "{house:?}");
    assert_eq!(lifts.cabs.len(), expected);
    for (i, &anchor) in anchors.iter().enumerate() {
        let cab = lifts
            .cabs
            .iter()
            .find(|cab| cab.cells.contains(&anchor))
            .expect("lift anchor");
        assert!(
            cab.powered && cab.cells.len() == 4,
            "unpowered or incomplete lift at {anchor:?}"
        );
        let end = anchors.get(i + 1).map_or(house.top(), |p| p[1]);
        let stops = cab.stops(city);
        assert_eq!(
            stops,
            (0..=end - anchor[1]).step_by(5).collect::<Vec<_>>(),
            "stops at {anchor:?} in {house:?}"
        );
        for rise in stops {
            assert!(
                cab.cells
                    .iter()
                    .any(|&[x, y, z]| beside(visited, [x, y + rise + 1, z])),
                "no landing at {anchor:?} + {rise} in {house:?}"
            );
        }
        let [x, y, z] = anchor;
        let mut rider = [x as f32 + 0.5, y as f32 + 1.0, z as f32 + 0.5];
        for up in [true, false] {
            for _ in 0..(end - y) / 5 {
                assert!(lifts.ride(city, rider, up));
                let target = rider[1] + if up { 5.0 } else { -5.0 };
                for _ in 0..180 {
                    lifts.step(city, &[rider], &[], 1.0 / 30.0);
                    rider[1] = lifts
                        .cabs
                        .iter()
                        .find(|c| c.cells.contains(&anchor))
                        .unwrap()
                        .floor();
                    if rider[1] == target {
                        break;
                    }
                }
                assert_eq!(rider[1], target, "cab at {anchor:?}");
            }
        }
    }
}

#[test]
fn from_the_street_to_every_storey_and_the_roof() {
    // All six ages, including both sides of the piston limit. Retain the
    // smallest possible upper floor after a three-cell setback.
    for (half, storeys, step, wall, bay) in [
        ([4, 4], 1, [99, 0], block::WOOD_PLANKS, 3),
        ([5, 7], 2, [99, 0], block::BRICK, 4),
        ([11, 7], 3, [99, 0], block::CLAY, 5),
        ([9, 11], 4, [99, 0], block::SANDSTONE, 3),
        ([11, 9], 14, [6, 1], block::BRICK, 4),
        ([10, 11], 19, [10, 2], block::CONCRETE, 5),
        ([11, 10], 20, [12, 3], block::CONCRETE, 3),
        ([11, 10], 26, [14, 2], block::BRICK, 4),
        ([9, 9], 30, [15, 3], block::CONCRETE, 4),
    ] {
        let house = House {
            half,
            storeys,
            step,
            wall,
            glass: block::GLASS,
            bay,
        };
        assert_eq!(house.top(), 5 * storeys);
        let city = place(&house, storeys as u32 * 73);
        let visited = walk(&city, &house);
        for floor in 0..=storeys {
            let y = floor * 5 + 1;
            assert!(
                visited.contains(&[0, y, 1 - half[1].min(5)]),
                "landing {floor} in {house:?}"
            );
        }
        furniture(&city, &house, &visited);
        shafts(&city, &house, &visited);
    }
}

/// Rooftop planting and outbuildings must leave the west doors of the last
/// cab open across the full width, even if another side offers an exit.
#[test]
fn the_top_landing_is_clear_for_every_roof_design() {
    for storeys in [19, 20] {
        let house = House {
            half: [9, 9],
            storeys,
            step: [10, 3],
            wall: block::CONCRETE,
            glass: block::GLASS,
            bay: 4,
        };
        let [x, _, z] = *house.lifts().last().unwrap();
        for seed in 0..64 {
            for v in [z, z + 1] {
                for h in 1..=4 {
                    let id = house
                        .cell([x - 1, house.top() + h, v], seed)
                        .unwrap_or(block::AIR);
                    assert_eq!(
                        id,
                        block::AIR,
                        "blocked roof exit at {v} for seed {seed} in {house:?}"
                    );
                }
            }
        }
    }
}

/// Grow the town through the simulation and reload its city records. Look up
/// the cars as the game does, without handing it any test platform positions.
#[test]
fn ride_from_a_grown_city_after_reloading_its_records() {
    use crate::{land, machines::Machines};
    use land::city::{FIELD, SIDE};
    let mut city = World::with_land(164, land::NEWEST);
    city.found_cities(&Vec::new());
    let middle = city.lines.cities[0].middle;
    city.towns.insert(middle, 1.0);
    for _ in 0..11000 {
        city.build_cities(&[], 1.0);
    }
    let mut restored = World::with_land(164, land::NEWEST);
    restored.found_cities(&city.city_rows());
    let c = &restored.lines.cities[0];
    let (i, k, h) = (0..SIDE * SIDE)
        .find_map(|n| {
            let (i, k) = (n % SIDE, n / SIDE);
            c.house(i, k).filter(|h| h.storeys == 30).map(|h| (i, k, h))
        })
        .expect("a tower with thirty floors");
    let (x, y, z) = (
        c.corner[0] + i * FIELD + FIELD / 2,
        c.lot(i, k),
        c.corner[1] + k * FIELD + FIELD / 2,
    );
    restored.stream_around(&[(x, z, 2)], 999, |_, _| ());
    let mut system = Machines::default();
    assert!(system.look(&mut restored, 1.0));
    let lifts = &mut system.lifts;
    let mut reached = 0;
    for [u, base, v] in h.lifts() {
        assert_eq!(base, reached, "no level transfer");
        let at = [x + u, y + base, z + v];
        let mut rider = [at[0] as f32 + 0.5, at[1] as f32 + 1., at[2] as f32 + 0.5];
        let current = |cars: &Lifts| {
            cars.cabs
                .iter()
                .find(|cab| cab.cells.contains(&at))
                .unwrap()
                .floor()
        };
        for _ in 0..=h.storeys {
            if !lifts.ride(&restored, rider, true) {
                break;
            }
            let target = rider[1] + 5.;
            for _ in 0..180 {
                lifts.step(&restored, &[rider], &[], 1. / 30.);
                rider[1] = current(lifts);
                if rider[1] == target {
                    break;
                }
            }
            assert_eq!(rider[1], target);
            reached += 5;
        }
    }
    assert_eq!(reached, h.top());
}

fn shop_with_stairs() -> (World, Cell, House) {
    city_plot(4..=6)
}

fn city_plot(levels: core::ops::RangeInclusive<i32>) -> (World, Cell, House) {
    use crate::land::{
        self,
        city::{FIELD, SIDE},
    };
    let mut world = World::with_land(164, land::NEWEST);
    world.found_cities(&Vec::new());
    let c = std::sync::Arc::make_mut(&mut world.lines.cities[0]);
    c.grow(9.0);
    let (i, k, house) = (0..SIDE * SIDE)
        .find_map(|n| {
            let (i, k) = (n % SIDE, n / SIDE);
            c.house(i, k)
                .filter(|h| levels.contains(&h.storeys))
                .map(|h| (i, k, h))
        })
        .expect("a generated building in this height range");
    let [a, b] = c.corner;
    let [x, y, z] = [
        a + i * FIELD + FIELD / 2,
        c.lot(i, k),
        b + k * FIELD + FIELD / 2,
    ];
    world.stream_around(&[(x, z, 2)], 999, |_, _| ());
    (world, [x, y, z], house)
}

#[test]
fn digging_out_one_tread_reverts_both_halves_of_only_that_flight() {
    use crate::mesh::{viewed, FLOATS_PER_VERTEX};
    let (mut world, [x, y, z], _) = shop_with_stairs();
    let (sx, sz) = (x - 4, z - 3);
    let flights = |world: &World, rise: f32| {
        let mesh = viewed(world, sx >> 4, (sz + rise as i32) >> 4, true);
        [0, 1].map(|floor| {
            mesh.vertices.chunks_exact(FLOATS_PER_VERTEX).any(|p| {
                p[7] > 0.99
                    && (p[1] - (y + 5 * floor + 1) as f32 - rise).abs() < 0.01
                    && (p[0] - (sx + 1) as f32).abs() < 1.0
                    && (p[2] - sz as f32 - rise).abs() < 0.55
            })
        })
    };
    for rise in [1.5, 3.5] {
        assert_eq!(flights(&world, rise), [true, true]);
    }
    let slab = viewed(&world, sx >> 4, sz >> 4, true);
    for lane in sx..sx + 2 {
        assert!(
            slab.vertices.chunks_exact(FLOATS_PER_VERTEX * 3).any(|t| {
                t.chunks_exact(FLOATS_PER_VERTEX).all(|p| {
                    p[7] > 0.99
                        && p[1] == (y + 1) as f32
                        && (p[0] - lane as f32 - 0.5).abs() <= 0.5
                        && (p[2] - sz as f32 - 1.5).abs() <= 0.5
                })
            }),
            "missing lobby floor under tread"
        );
    }
    let other = (sx >> 4, z >> 4);
    world.chunks.get_mut(&other).unwrap().dirty = false;
    assert_eq!(world.get_block(sx + 1, y + 1, sz + 1), block::WOOD_PLANKS);
    world.set_block(sx + 1, y + 1, sz + 1, block::AIR);
    assert!(world.chunks.get(&other).unwrap().dirty);
    for rise in [1.5, 3.5] {
        assert_eq!(flights(&world, rise), [false, true]);
    }
}

#[test]
fn a_player_porch_replaces_the_shop_canopy_across_the_chunk_border() {
    use crate::mesh::{viewed, FLOATS_PER_VERTEX};
    let (mut world, [x, y, z], house) = shop_with_stairs();
    let front = z - house.half[1];
    let owner = (x >> 4, front >> 4);
    let canopy = |world: &World| {
        let mesh = viewed(world, owner.0, owner.1, true);
        mesh.vertices.chunks_exact(FLOATS_PER_VERTEX).any(|p| {
            (0.96..0.995).contains(&p[7])
                && p[8] < -0.1
                && (p[0] - x as f32 - 0.5).abs() < 3.0
                && (p[1] - y as f32 - 4.25).abs() < 0.5
                && (p[2] - front as f32).abs() < 2.0
        })
    };
    for u in -1..=1 {
        assert_eq!(world.get_block(x + u, y + 4, front), house.wall);
        for dy in 1..=3 {
            assert_eq!(world.get_block(x + u, y + dy, front), block::AIR);
        }
    }
    assert!(canopy(&world), "missing initial awning at {x},{y},{front}");
    // A supported post reaches only the lower edge of the valance. No
    // lighting change in the owner's chunk should be needed to redraw it.
    for h in 1..=2 {
        world.set_block(x - 3, y + h, front - 2, block::STONE);
    }
    assert!(canopy(&world));
    world.chunks.get_mut(&owner).unwrap().dirty = false;
    world.set_block(x - 3, y + 3, front - 2, block::STONE);
    assert!(world.chunks.get(&owner).unwrap().dirty);
    assert!(!canopy(&world));
    world.set_block(x - 3, y + 3, front - 2, block::AIR);
    assert!(canopy(&world));
    world.set_block(x - 1, y + 4, front, block::AIR);
    assert!(!canopy(&world));
}

#[test]
fn the_street_light_obeys_the_clock_until_the_player_rebuilds_it() {
    use crate::mesh::{viewed, FLOATS_PER_VERTEX};
    let (mut world, [x, _, z], _) = shop_with_stairs();
    let lens = |w: &World, x: i32, z: i32| {
        let mesh = viewed(w, x >> 4, z >> 4, false);
        mesh.vertices.chunks_exact(FLOATS_PER_VERTEX).any(|p| {
            p[9] == -4.5 && p[5] == 2.5 && p[0].floor() as i32 == x && p[2].floor() as i32 == z
        })
    };
    for (u, v) in [(-14, -6), (-6, -14), (13, 5), (5, 13)] {
        let (x, z) = (x + u, z + v);
        if !lens(&world, x, z) {
            continue;
        }
        let y = (4..250)
            .find(|&y| world.get_block(x, y, z) == block::LAMP_ON)
            .unwrap();
        world.set_block(x, y, z, block::AIR);
        world.set_block(x, y, z, block::LAMP_ON);
        assert!(!lens(&world, x, z));
        return;
    }
    panic!("expected a street light beside a grown shop");
}

#[test]
fn the_foyer_has_ceiling_lights_a_desk_and_an_open_lift_gate() {
    use crate::mesh::{viewed, FLOATS_PER_VERTEX};
    let (mut world, [x, y, z], h) = shop_with_stairs();
    let door = z - h.half[1];
    assert_eq!(world.get_block(x + 2, y + 1, door + 2), block::TABLE);
    for u in -1..=1 {
        for v in 0..4 {
            assert_eq!(world.get_block(x + u, y + 1, door + v), block::AIR);
        }
    }
    let fittings = |w: &World| {
        let mesh = viewed(w, x >> 4, z >> 4, true);
        let points = || mesh.vertices.chunks_exact(FLOATS_PER_VERTEX);
        let glow = points().any(|p| {
            p[5] == 2.5
                && (p[1] - y as f32 - 4.832).abs() < 0.01
                && (p[0] - x as f32 - 5.5).abs() < 0.3
                && (p[2] - z as f32 - 5.5).abs() < 0.3
        });
        let frame = points()
            .filter(|p| {
                (p[0] - x as f32 - 0.978).abs() < 0.002
                    && p[6] == -1.
                    && p[1] > y as f32 + 1.
                    && p[1] < y as f32 + 3.
                    && (p[2] - z as f32 - 3.).abs() < 1.5
            })
            .count();
        (glow, frame)
    };
    assert_eq!(fittings(&world), (true, 12));
    world.set_block(x + 4, y + 4, z + 5, block::STONE);
    assert_eq!(fittings(&world), (false, 12));
    world.set_block(x + 4, y + 4, z + 5, block::AIR);
    world.set_block(x + 5, y + 4, z + 5, block::AIR);
    assert_eq!(fittings(&world), (false, 12));
    world.set_block(x + 1, y + 1, z + 2, block::STONE);
    assert_eq!(fittings(&world), (false, 0));
}

#[test]
fn an_edit_removes_one_roof_slope_across_both_chunks() {
    use crate::mesh::{viewed, FLOATS_PER_VERTEX};
    for storeys in [1, 2] {
        let (mut world, [x, base, z], h) = city_plot(storeys..=storeys);
        let y = base + h.top();
        let slopes = |w: &World| {
            [(-1, -1), (-1, 0), (0, -1), (0, 0)].map(|(i, k)| {
                let m = viewed(w, (x >> 4) + i, (z >> 4) + k, true);
                m.vertices.chunks_exact(FLOATS_PER_VERTEX).any(|p| {
                    (0.82..0.94).contains(&p[7])
                        && p[6].abs() > 0.35
                        && p[8] == 0.
                        && p[1] > y as f32 + 2.5
                        && (p[0] - x as f32).abs() < 4.
                        && (p[2] - z as f32).abs() < 4.
                })
            })
        };
        assert_eq!(slopes(&world), [true; 4]);
        let across = ((x >> 4) - 1, z >> 4);
        world.chunks.get_mut(&across).unwrap().dirty = false;
        world.set_block(x - 2, y + 2, z - 4, block::STONE);
        assert!(world.chunks.get(&across).unwrap().dirty);
        assert_eq!(slopes(&world), [false, false, true, true]);
    }
}
