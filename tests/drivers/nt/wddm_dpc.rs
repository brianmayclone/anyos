// SPDX-License-Identifier: MIT
//! Host checks of the Win64 KDPC importance field and the domain's queue policy.
extern crate alloc;

#[path = "../../../drivers/nt/dpc.rs"]
mod dpc;

use std::collections::VecDeque;

type Queue = VecDeque<(usize, u64, u64, u64)>;

fn insert(queue: &mut Queue, block: &mut [u8; 64], level: u32, stamp: u64) -> bool {
    let ptr = block.as_mut_ptr();
    unsafe {
        dpc::set_importance(ptr, level);
        dpc::enqueue(queue, (ptr as usize, stamp + 1, stamp + 2, stamp), dpc::at_head(ptr))
    }
}

#[test]
fn importance_only_updates_byte_one() {
    let mut block = [0xa5; 64];
    assert_eq!(dpc::MEDIUM, 1);
    for level in [dpc::MEDIUM, 0, 3, 2] {
        unsafe { dpc::set_importance(block.as_mut_ptr(), level) };
        let mut expected = [0xa5; 64];
        expected[1] = level as u8;
        assert_eq!(block, expected);
    }
}

#[test]
fn only_high_goes_to_the_front() {
    let mut queue = Queue::new();
    let mut blocks = [[0; 64]; 6];
    for (i, level) in [0, 1, 2, 3, 2, 1].into_iter().enumerate() {
        assert!(insert(&mut queue, &mut blocks[i], level, i as u64));
    }
    for i in [4, 2, 0, 1, 3, 5] {
        let t = i as u64;
        assert_eq!(queue.pop_front(), Some((blocks[i].as_ptr() as usize, t + 1, t + 2, t)));
    }
    assert!(queue.is_empty());
}

#[test]
fn a_new_priority_takes_effect_only_on_reinsertion() {
    let mut queue = Queue::new();
    let mut a = [0; 64];
    let mut b = [0; 64];
    assert!(insert(&mut queue, &mut a, 1, 10));
    assert!(insert(&mut queue, &mut b, 0, 20));
    let before = queue.clone();
    assert!(!insert(&mut queue, &mut b, 2, 30));
    assert_eq!(queue, before);
    queue.pop_back();
    let id = b.as_ptr() as usize;
    assert!(dpc::enqueue(&mut queue, (id, 1, 2, 40), unsafe { dpc::at_head(b.as_ptr()) }));
    assert_eq!(queue.pop_front(), Some((id, 1, 2, 40)));
    assert_eq!(queue, VecDeque::from([before[0]]));
}
