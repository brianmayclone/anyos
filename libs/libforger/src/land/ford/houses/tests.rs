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
