//! Test Glockenfurt's local house plans without the street generator. The
//! dimensions here describe the reserved lots, independently of the sampler.
use super::{cell, Role};
use crate::block;
use alloc::{
    collections::{BTreeSet, VecDeque},
    vec::Vec,
};
const HEIGHT: i32 = 52;
const LOTS: [(Role, i32, i32); 8] = [
    (Role::Hall, 39, 25),
    (Role::Belfry, 9, 9),
    (Role::Inn, 17, 15),
    (Role::Smith, 15, 13),
    (Role::Store, 13, 13),
    (Role::Show, 21, 19),
    (Role::Home, 13, 13),
    (Role::Station, 27, 13),
];

#[test]
fn ford_plans_preserve_the_street_and_neighbouring_lots_in_every_era() {
    for (role, width, depth) in LOTS {
        let w = width / 2;
        for era in 1..=5 {
            for v in -1..=depth {
                for u in -w - 1..=w + 1 {
                    for up in -1..=HEIGHT + 1 {
                        if u.abs() <= w && (0..depth).contains(&v) && (0..=HEIGHT).contains(&up) {
                            continue;
                        }
                        // Even writing air outside the plot destroys other buildings.
                        assert_eq!(
                            cell(role, era, [u + w, up, v], 167),
                            None,
                            "{role:?} era {era} outside plot at {u},{up},{v}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn ford_plans_repeat_when_columns_and_eras_are_loaded_in_reverse() {
    for (role, width, depth) in LOTS {
        let w = width / 2;
        let mut plan = Vec::new();
        for era in 1..=5 {
            for v in 0..depth {
                for u in -w..=w {
                    for up in 0..=HEIGHT {
                        plan.push(cell(role, era, [u + w, up, v], 167));
                    }
                }
            }
        }
        for era in (1..=5).rev() {
            for v in (0..depth).rev() {
                for u in (-w..=w).rev() {
                    for up in (0..=HEIGHT).rev() {
                        assert_eq!(
                            cell(role, era, [u + w, up, v], 167),
                            plan.pop().unwrap(),
                            "{role:?} era {era} changed at {u},{up},{v}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn ford_front_doors_lead_from_the_street_into_the_interior() {
    for (role, _, depth) in LOTS {
        for era in 1..=5 {
            for seed in [0, 164, u32::MAX] {
                let reached = accessible_floor(role, era, seed, 0, HEIGHT);
                assert!(reached.iter().any(|&[_,v]|v>=depth/3),
                    "{role:?} era {era} seed {seed}: no two-cell-high route from the street, reached {reached:?}");
            }
        }
    }
}

/// Follow a specific walk from the street. Probing only the destination by
/// flood fill would also pass when a second, intact staircase masks a gap.
fn walk(role: Role, era: u8, [x, y, v]: [i32; 3]) {
    let at = |h| cell(role, era, [x, h, v], 164);
    assert!(
        at(y - 1).is_some_and(block::is_solid),
        "{role:?} era {era} missing floor under {x},{y},{v}"
    );
    for h in y..=y + 1 {
        assert_eq!(
            at(h),
            Some(block::AIR),
            "{role:?} era {era} blocked at {x},{h},{v}"
        );
    }
}

/// Both stair rungs and bell ladder face the next cell along the depth
/// axis. A rung across a landing needs backing just like the others.
fn rung(role: Role, era: u8, seed: u32, [x, y, v]: [i32; 3]) {
    let at = |z| cell(role, era, [x, y, z], seed);
    assert_eq!(
        at(v).and_then(block::set).map(|s| (s.item, s.direction)),
        Some((block::LADDER, 2)),
        "{role:?} era {era} seed {seed} missing or reversed rung at {x},{y},{v}"
    );
    assert!(
        at(v + 1).is_some_and(block::is_solid),
        "{role:?} era {era} seed {seed} unsupported rung at {x},{y},{v}"
    );
}

#[test]
fn both_hall_stairs_lead_from_the_market_to_the_council_table() {
    let hall = Role::Hall;
    let [width, depth] = hall.size();
    assert!(matches!([width, depth], [39, 25] | [31, 23]));
    let centre = width / 2;
    for era in 1..=5 {
        for v in 0..=7 {
            walk(hall, era, [centre, 1, v]);
        }
        for x in centre - 10..=centre + 10 {
            walk(hall, era, [x, 1, 7]);
            walk(hall, era, [x, 7, 19]);
        }
        for x in [centre - 10, centre + 10] {
            for rise in 0..6 {
                let (y, v) = (rise + 1, rise + 8);
                rung(hall, era, 164, [x, y, v]);
                assert_eq!(
                    cell(hall, era, [x, y - 1, v], 164),
                    Some(block::WOOD_PLANKS)
                );
                // Clear the player's head before moving onto the next tread.
                for h in y + 1..=y + 2 {
                    assert_eq!(
                        cell(hall, era, [x, h, v], 164),
                        Some(block::AIR),
                        "era {era} blocked above tread at {x},{h},{v}"
                    );
                }
            }
            for v in 14..=19 {
                walk(hall, era, [x, 7, v]);
            }
        }
        assert_eq!(cell(hall, era, [centre, 7, 20], 164), Some(block::TABLE));
    }
}

#[test]
fn the_bell_ladder_reaches_each_landing_and_the_open_bell_deck() {
    let tower = Role::Belfry;
    for (era, deck) in [(1, 8), (2, 24), (3, 24), (4, 28), (5, 32)] {
        let tip = deck + 11;
        assert!(era == 1 || tip > 34);
        assert!(cell(tower, era, [4, tip, 4], 164).is_some());
        assert_eq!(cell(tower, era, [4, tip + 1, 4], 164), None);
        let cap = cell(tower, era, [4, deck + 10, 4], 164).unwrap();
        assert!(block::is_solid(cap) && !block::is_glass(cap));
        for v in 0..=6 {
            walk(tower, era, [4, 1, v]);
        }
        assert!(cell(tower, era, [4, 0, 7], 164).is_some_and(block::is_solid));
        for y in 1..=deck {
            rung(tower, era, 164, [4, y, 7]);
            if y % 4 == 0 {
                walk(tower, era, [4, y + 1, 6]);
            }
        }
        for y in deck + 1..=deck + 2 {
            assert_eq!(cell(tower, era, [4, y, 7], 164), Some(block::AIR));
        }
        for x in 2..=6 {
            walk(tower, era, [x, deck + 1, 6]);
        }
    }
}

#[test]
fn station_seats_turn_with_the_platform_and_are_ordinary_chairs() {
    for era in 1..=5 {
        let chair = cell(Role::Station, era, [7, 1, 2], 164).unwrap();
        assert_eq!(block::item(chair), block::CHAIR);
        for turn in 0..4 {
            assert_eq!(
                block::set(block::turned(chair, turn)).unwrap().direction,
                turn
            );
        }
        let seat = cell(Role::Show, era, [12, 1, 5], 164).unwrap();
        assert_eq!(block::set(seat).unwrap().direction, 2);
    }
}

/// Walk inward from the street on the ground floor or out from the ladder
/// on an upper storey. The shaft itself is not a floor or a landing.
fn accessible_floor(role: Role, era: u8, seed: u32, floor: i32, roof: i32) -> BTreeSet<[i32; 2]> {
    let [width, depth] = role.size();
    let ladder = [width / 2 - 3, depth - 2];
    let start = if floor == 0 { [width / 2, -1] } else { ladder };
    let mut queue = VecDeque::from([start]);
    let mut reached = BTreeSet::new();
    while let Some([x, z]) = queue.pop_front() {
        for [dx, dz] in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
            let at @ [u, v] = [x + dx, z + dz];
            if !(1..width - 1).contains(&u)
                || !(0..depth - 1).contains(&v)
                || (v == 0 && (floor != 0 || u != width / 2))
                || (floor != 0 && at == ladder)
                || reached.contains(&at)
            {
                continue;
            }
            let sample = |dy| cell(role, era, [u, floor + dy, v], seed);
            if sample(0).is_some_and(block::is_solid)
                && (1..=2).all(|dy| match sample(dy).map(block::item) {
                    Some(block::AIR | block::DOOR | block::LADDER) => true,
                    None => floor == roof,
                    _ => false,
                })
            {
                reached.insert(at);
                queue.push_back(at);
            }
        }
    }
    reached
}

#[test]
fn ford_homes_and_stores_have_an_unbroken_climb_from_the_street_to_the_roof() {
    for role in [Role::Home, Role::Store] {
        let [width, depth] = role.size();
        let [x, v] = [width / 2 - 3, depth - 2];
        for seed in [0u32, 1, 2, 3, 4, 164, u32::MAX] {
            for (era, levels) in [
                (2, 2),
                (3, 2 + seed % 2),
                (4, 3 + seed % 2),
                (5, 5 + seed % 5),
            ] {
                let roof = 5 * levels as i32;
                assert!(
                    accessible_floor(role, era, seed, 0, roof).contains(&[x, v]),
                    "{role:?} era {era} seed {seed}: ladder unreachable from street"
                );
                for y in 1..=roof {
                    rung(role, era, seed, [x, y, v]);
                }
                for y in roof + 1..=roof + 2 {
                    assert!(
                        matches!(cell(role, era, [x, y, v], seed), None | Some(block::AIR)),
                        "{role:?} era {era} seed {seed}: roof exit obstructed at {y}"
                    );
                }
                for floor in (5..=roof).step_by(5) {
                    let landing = accessible_floor(role, era, seed, floor, roof);
                    assert!(landing.iter().any(|&[_,z]| z<=depth/2),
                        "{role:?} era {era} seed {seed}: no route from ladder into level at {floor}");
                }
            }
        }
    }
}

#[test]
fn rooftop_gardens_end_at_the_last_setback() {
    for role in [Role::Store, Role::Home] {
        for seed in 0..5 {
            let roof = 5 * (5 + seed as i32);
            for v in 0..13 {
                for x in 0..13 {
                    if cell(role, 5, [x, roof + 1, v], seed).is_some() {
                        assert!(cell(role, 5, [x, roof, v], seed).is_some_and(block::is_solid));
                    }
                }
            }
        }
    }
}

#[test]
fn the_market_changes_from_wooden_porches_to_lit_signs_and_landing_pads() {
    for role in [Role::Inn, Role::Show] {
        let w = role.size()[0] / 2;
        assert_eq!(cell(role, 1, [w, 4, 0], 0), Some(block::WOOD_PLANKS));
        let base = if role == Role::Show { 9 } else { 6 };
        for h in 1..=5 {
            assert!((0..=2 * w).any(|x| cell(role, 3, [x, base + h, 0], 0) == Some(block::LAMP_ON)));
        }
    }
    assert_eq!(cell(Role::Home, 5, [6, 45, 8], 4), Some(block::CONCRETE));
    assert_eq!(cell(Role::Store, 5, [9, 9, 1], 4), Some(block::LEAVES));
    assert_eq!(cell(Role::Store, 5, [9, 10, 1], 4), Some(block::MOSS));
}

#[test]
fn the_marquee_has_an_opaque_unlit_back() {
    for (role, w, h, half) in [(Role::Inn, 8, 6, 7), (Role::Show, 10, 9, 9)] {
        for x in w - half..=w + half {
            for y in h..=h + 6 {
                assert_eq!(cell(role, 3, [x, y, 1], 0), Some(block::BASALT));
            }
        }
    }
}
