//! Test Glockenfurt's local house plans without the street generator. The
//! dimensions here describe the reserved lots, independently of the sampler.
use super::{cell, Role};
use crate::block;
use alloc::{
    collections::{BTreeSet, VecDeque},
    vec::Vec,
};
const LOTS: [(Role, i32, i32); 8] = [
    (Role::Hall, 31, 23),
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
                    for up in -1..=33 {
                        if u.abs() <= w && (0..depth).contains(&v) && (0..=32).contains(&up) {
                            continue;
                        }
                        // Even writing air outside the plot destroys other buildings.
                        assert_eq!(
                            cell(role, era, [u + w, up, v], 164),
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
                    for up in 0..=32 {
                        plan.push(cell(role, era, [u + w, up, v], 164));
                    }
                }
            }
        }
        for era in (1..=5).rev() {
            for v in (0..depth).rev() {
                for u in (-w..=w).rev() {
                    for up in (0..=32).rev() {
                        assert_eq!(
                            cell(role, era, [u + w, up, v], 164),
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
    for (role, width, depth) in LOTS {
        for era in 1..=5 {
            for seed in [0, 164, u32::MAX] {
                // Start on the road facing the front door. No detour round
                // the house, climbing a table or walking through a window.
                let mut queue = VecDeque::from([[0, -1]]);
                let mut reached = BTreeSet::new();
                while let Some([x, z]) = queue.pop_front() {
                    for [dx, dz] in [[0, 1], [1, 0], [0, -1], [-1, 0]] {
                        let (u, v): (i32, i32) = (x + dx, z + dz);
                        if u.abs() >= width / 2
                            || v < 0
                            || v >= depth - 1
                            || (v == 0 && u != 0)
                            || reached.contains(&[u, v])
                        {
                            continue;
                        }
                        let at = |up| cell(role, era, [u + width / 2, up, v], seed);
                        if at(0).is_some_and(block::is_solid)
                            && (1..=2).all(|up| {
                                matches!(
                                    at(up).map(block::item),
                                    Some(block::AIR | block::DOOR | block::LADDER)
                                )
                            })
                        {
                            reached.insert([u, v]);
                            queue.push_back([u, v]);
                        }
                    }
                }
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
fn rung(role: Role, era: u8, [x, y, v]: [i32; 3]) {
    let at = |z| cell(role, era, [x, y, z], 164);
    assert_eq!(
        at(v).and_then(block::set).map(|s| (s.item, s.direction)),
        Some((block::LADDER, 2)),
        "{role:?} era {era} missing or reversed rung at {x},{y},{v}"
    );
    assert!(
        at(v + 1).is_some_and(block::is_solid),
        "{role:?} era {era} unsupported rung at {x},{y},{v}"
    );
}

#[test]
fn both_hall_stairs_lead_from_the_market_to_the_council_table() {
    let hall = Role::Hall;
    for era in 1..=5 {
        for v in 0..=7 {
            walk(hall, era, [15, 1, v]);
        }
        for x in 5..=25 {
            walk(hall, era, [x, 1, 7]);
            walk(hall, era, [x, 7, 19]);
        }
        for x in [5, 25] {
            for rise in 0..6 {
                let (y, v) = (rise + 1, rise + 8);
                rung(hall, era, [x, y, v]);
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
        assert_eq!(cell(hall, era, [15, 7, 20], 164), Some(block::TABLE));
    }
}

#[test]
fn the_bell_ladder_reaches_each_landing_and_the_open_bell_deck() {
    let tower = Role::Belfry;
    for (era, deck) in [(1, 8), (2, 12), (3, 16), (4, 20), (5, 20)] {
        let cap = cell(tower, era, [4, deck + 10, 4], 164).unwrap();
        assert!(block::is_solid(cap) && !block::is_glass(cap));
        for v in 0..=6 {
            walk(tower, era, [4, 1, v]);
        }
        assert!(cell(tower, era, [4, 0, 7], 164).is_some_and(block::is_solid));
        for y in 1..=deck {
            rung(tower, era, [4, y, 7]);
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
