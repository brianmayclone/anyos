// SPDX-License-Identifier: MIT
//! Waking a PCI function that somebody has left asleep, on the host
use std::{cell::RefCell, collections::BTreeMap};
#[path = "../../kernel/src/drivers/pci/awake.rs"]
mod awake;

const AT: u8 = 0x60;
/// A function that forgets its addresses when it wakes up, or keeps them, or stays asleep
fn run(state: u32, forgets: bool, wakes: bool) -> ((u32, u32), BTreeMap<u8, u32>, usize) {
    let space = RefCell::new(BTreeMap::from([(4, 6), (0x10, 0xf000_0000), (0x14, 0xc), (0x3c, 0x10b), (AT + 4, state)]));
    let writes = RefCell::new(0);
    let access = |o: u8, _: u8, v: Option<u32>| {
        let mut space = space.borrow_mut();
        if let Some(v) = v {
            *writes.borrow_mut() += 1;
            assert!(o != AT + 4 || v & 0x8000 == 0, "a wake event was cleared");
            if o == AT + 4 && !wakes {
                return Some(0);
            }
            space.insert(o, v);
            if o == AT + 4 && forgets {
                [4, 0x10, 0x14, 0x3c].map(|o| space.insert(o, 0));
            }
        }
        Some(space.get(&o).copied().unwrap_or(0))
    };
    let waited = RefCell::new(0);
    let result = awake::wake(AT, access, |ms| *waited.borrow_mut() += ms);
    assert!(result.0 == 0 || *waited.borrow() >= 10, "the specification wants 10 ms");
    let (space, writes) = (space.borrow().clone(), *writes.borrow());
    (result, space, writes)
}

#[test]
fn a_function_that_is_awake_is_left_alone() {
    let (result, _, writes) = run(0x8000, true, true);
    assert_eq!((result, writes), ((0, 0), 0));
}
#[test]
fn a_sleeping_function_wakes_up_with_its_addresses() {
    for forgets in [true, false] {
        for state in 1..4 {
            let (result, space, _) = run(0x8000 | state, forgets, true);
            assert_eq!(result, (state, 0));
            assert_eq!([4, 0x10, 0x14, 0x3c].map(|o| space[&o]), [6, 0xf000_0000, 0xc, 0x10b]);
        }
    }
}
#[test]
fn one_that_stays_asleep_is_named() {
    assert_eq!(run(3, false, false).0, (3, 3));
}
