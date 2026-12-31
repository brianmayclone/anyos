// SPDX-License-Identifier: MIT
//! Order of work on a card, fences and hangs, for Windows display drivers.
//!     rustc --edition 2021 --test tests/drivers/nt/wddm_schedule.rs -o build/wddm-schedule && build/wddm-schedule
#[path = "../../../drivers/nt/wddm/schedule/mod.rs"]
mod schedule;

use schedule::*;
use Item::*;

fn started(s: &mut Scheduler, now: u64) -> Vec<(u32, u64)> {
    s.next(now).iter().map(|s| (s.context, s.job)).collect()
}

fn finish(s: &mut Scheduler, start: Start) {
    assert_eq!(s.done(start.engine, start.number), Some(start));
}

#[test]
fn contexts_take_turns_and_priority_goes_first() {
    let mut s = Scheduler::new(1);
    for (id, priority) in [(1, 0), (2, 0), (3, 5)] {
        s.add_context(id, 0, priority).unwrap();
        for job in 0..3 {
            s.push(id, Run { job: id as u64 * 10 + job }).unwrap();
        }
    }
    let mut order = Vec::new();
    while let Some(&start) = s.next(0).first() {
        assert!(s.next(0).is_empty(), "one at a time");
        order.push(start.job);
        finish(&mut s, start);
    }
    assert_eq!(order, [30, 31, 32, 10, 20, 11, 21, 12, 22]);
}

#[test]
fn low_priority_does_not_starve() {
    let mut s = Scheduler::new(1);
    s.add_context(1, 0, 0).unwrap();
    s.add_context(2, 0, 9).unwrap();
    s.push(1, Run { job: 1 }).unwrap();
    for now in (0..2_000).step_by(16) {
        s.push(2, Run { job: 2 }).unwrap();
        let start = s.next(now)[0];
        finish(&mut s, start);
        if start.context == 1 {
            assert!((500..600).contains(&now));
            return;
        }
    }
    panic!("never served");
}

#[test]
fn fences_join_engines_and_programs() {
    let mut s = Scheduler::new(2);
    s.add_context(1, 0, 0).unwrap();
    s.add_context(2, 1, 0).unwrap();
    s.add_fence(7, 10).unwrap();
    s.push(2, Wait { fence: 7, value: 11 }).unwrap();
    s.push(2, Run { job: 20 }).unwrap();
    s.push(1, Run { job: 10 }).unwrap();
    s.push(1, Signal { fence: 7, value: 11 }).unwrap();
    s.push(1, Wait { fence: 7, value: 12 }).unwrap();
    s.push(1, Run { job: 11 }).unwrap();
    let start = s.next(0);
    assert_eq!(start.len(), 1);
    assert!(s.next(1).is_empty());
    assert_eq!(s.fence(7), Some(10), "the work has only started");
    finish(&mut s, start[0]);
    assert_eq!(started(&mut s, 2), [(2, 20)]);
    assert_eq!(s.fence(7), Some(11));
    s.signal(7, 12).unwrap();
    assert_eq!(started(&mut s, 3), [(1, 11)]);
    s.signal(7, 5).unwrap();
    assert_eq!(s.fence(7), Some(12), "never back");
}

#[test]
fn a_removed_fence_lets_go() {
    let mut s = Scheduler::new(1);
    s.add_context(1, 0, 0).unwrap();
    s.add_fence(1, 0).unwrap();
    s.push(1, Wait { fence: 1, value: 1 }).unwrap();
    s.push(1, Run { job: 1 }).unwrap();
    assert!(s.next(0).is_empty());
    s.remove_fence(1);
    assert_eq!(started(&mut s, 0), [(1, 1)]);
    assert_eq!(s.push(1, Wait { fence: 1, value: 1 }), Err(Error::Invalid));
}

#[test]
fn a_hang_is_stopped_and_then_reset() {
    let mut s = Scheduler::new(2);
    for id in 1..=2 {
        s.add_context(id, 0, 0).unwrap();
        s.push(id, Run { job: id as u64 }).unwrap();
    }
    let start = s.next(100)[0];
    assert!(s.check(2_099).is_empty());
    assert_eq!(s.check(2_100), [Action::Preempt { engine: 0 }]);
    assert!(s.check(2_200).is_empty(), "asked only once");
    assert_eq!(s.check(4_100), [Action::Reset { engine: 0, context: 1 }]);
    let (mut gone, usable) = s.reset(4_100);
    gone.sort();
    assert_eq!((gone, usable), (vec![1, 2], true));
    assert_eq!(s.done(start.engine, start.number), None, "a late report");
    assert_eq!(s.push(2, Run { job: 3 }), Err(Error::Lost));
    s.add_context(3, 0, 0).unwrap();
    s.push(3, Run { job: 4 }).unwrap();
    assert_eq!(started(&mut s, 4_200), [(3, 4)]);
}

#[test]
fn stopped_work_goes_on_later_in_order() {
    let mut s = Scheduler::new(1);
    s.add_context(1, 0, 0).unwrap();
    s.push(1, Run { job: 1 }).unwrap();
    s.push(1, Run { job: 2 }).unwrap();
    let start = s.next(0)[0];
    assert_eq!(s.preempted(0, start.number), None);
    assert_eq!(s.preempted(0, start.number), None, "only once");
    let again = s.next(0)[0];
    assert_eq!(again.job, 1);
    assert_ne!(again.number, start.number);
    assert_eq!(s.remove_context(1), [2]);
    assert_eq!(s.preempted(0, again.number), Some(1), "nobody is left to run it");
    assert!(s.next(0).is_empty());
}

#[test]
fn a_card_that_keeps_hanging_stays_off() {
    let mut s = Scheduler::new(1);
    for i in 0..RESETS as u64 {
        assert!(s.reset(i * 1_000).1);
    }
    assert!(!s.reset(10_000).1);
    let mut s = Scheduler::new(1);
    assert!((0..100).all(|i| s.reset(i * 15_000).1), "rare hangs are forgiven");
}

#[test]
fn limits() {
    let mut s = Scheduler::new(1);
    assert_eq!(s.add_context(1, 1, 0), Err(Error::Invalid));
    s.add_context(1, 0, 0).unwrap();
    assert_eq!(s.add_context(1, 0, 0), Err(Error::Invalid));
    assert_eq!(s.push(2, Run { job: 1 }), Err(Error::Invalid));
    assert_eq!(s.push(1, Signal { fence: 9, value: 1 }), Err(Error::Invalid));
    let n = (0..100_000).take_while(|&job| s.push(1, Run { job }).is_ok()).count();
    assert_eq!((n, s.push(1, Run { job: 0 })), (4_096, Err(Error::Full)));
    assert_eq!(s.done(5, 1), None);
}

/// Every job runs once, in the order of its context, and no engine idles.
#[test]
fn random_programs_lose_no_work() {
    let mut seed = 0x9e37_79b9u64;
    let mut random = |limit: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % limit
    };
    let mut s = Scheduler::new(3);
    s.add_fence(1, 0).unwrap();
    for id in 0..9 {
        s.add_context(id, id as usize % 3, random(4) as i32).unwrap();
    }
    let (mut given, mut run) = (vec![0u64; 9], vec![0u64; 9]);
    let (mut active, mut value) = (Vec::<Start>::new(), 0);
    for now in 0..60_000 {
        let id = random(9) as u32;
        match random(5) {
            0 | 1 if now < 50_000 => {
                if s.push(id, Run { job: given[id as usize] }).is_ok() {
                    given[id as usize] += 1;
                }
            }
            2 if now < 50_000 => {
                value += 1;
                // Only a later context waits for an earlier one, so none wait for each other.
                let _ = s.push(0, Signal { fence: 1, value }).and_then(|_| s.push(1 + id % 8, Wait { fence: 1, value }));
            }
            _ if !active.is_empty() => {
                let start = active.swap_remove(random(active.len() as u64) as usize);
                if random(4) == 0 {
                    run[start.context as usize] -= 1;
                    assert_eq!(s.preempted(start.engine, start.number), None);
                } else {
                    finish(&mut s, start);
                }
            }
            _ => {}
        }
        for start in s.next(now) {
            assert!(active.iter().all(|a| a.engine != start.engine));
            assert_eq!(start.job, run[start.context as usize]);
            run[start.context as usize] += 1;
            active.push(start);
        }
    }
    loop {
        active.extend(s.next(60_000));
        let Some(start) = active.pop() else { break };
        if start.job >= run[start.context as usize] {
            run[start.context as usize] = start.job + 1;
        }
        finish(&mut s, start);
    }
    assert_eq!(given, run);
}

#[test]
fn long_work_of_high_priority_leaves_room() {
    for high in 1..=3 {
        let mut s = Scheduler::new(1);
        s.add_context(0, 0, 0).unwrap();
        s.push(0, Run { job: 0 }).unwrap();
        for id in 1..=high {
            s.add_context(id, 0, 5).unwrap();
            (0..60).for_each(|job| s.push(id, Run { job }).unwrap());
        }
        let (mut active, mut served) = (None::<(Start, u64)>, None);
        for now in (0..30_000).step_by(10) {
            if let Some((start, _)) = active.filter(|(_, since)| now - since >= 600) {
                finish(&mut s, start);
                active = None;
            }
            for start in s.next(now) {
                if start.context == 0 {
                    served = Some(now);
                }
                active = Some((start, now));
            }
        }
        assert!(served.is_some_and(|at| at <= 600 * (high as u64 + 1)), "{high}: {served:?}");
    }
}

/// As in wddm_memory.rs: from a C compiler, fed with Microsoft's declarations.
#[test]
fn layouts_match_the_published_interface() {
    use schedule::abi::*;
    use std::mem::{offset_of, size_of};
    assert_eq!((size_of::<CreateProcess>(), offset_of!(CreateProcess, name)), (56, 48));
    assert_eq!((size_of::<CreateDevice>(), offset_of!(CreateDevice, process)), (32, 24));
    assert_eq!((size_of::<CreateContext>(), offset_of!(CreateContext, info)), (72, 36));
    assert_eq!((size_of::<SetRoot>(), offset_of!(SetRoot, entries)), (32, 24));
    assert_eq!((size_of::<Submit>(), offset_of!(Submit, number), offset_of!(Submit, address)), (96, 60, 80));
    assert_eq!((size_of::<SubmitVirtual>(), offset_of!(SubmitVirtual, number)), (64, 40));
    assert_eq!(size_of::<Preempt>(), 16);
}

#[test]
fn reports_of_the_driver() {
    use schedule::abi::Notice;
    let data = |words: &[u32]| words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
    assert_eq!(Notice::read(&data(&[1, 0, 7, 2, 0])), Some(Notice::Done { number: 7, node: 2, engine: 0 }));
    let stopped = Notice::Stopped { request: 9, last: 7, node: 1, engine: 0 };
    assert_eq!(Notice::read(&data(&[2, 0, 9, 7, 1, 0])), Some(stopped));
    let failed = Notice::Failed { number: 7, status: 0xc000_0001, node: 1, engine: 0 };
    assert_eq!(Notice::read(&data(&[4, 0, 7, 0xc000_0001, 1, 0])), Some(failed));
    let mut fault = [0u32; 14];
    (fault[0], fault[2], fault[10], fault[11], fault[12]) = (9, 7, 0x1000, 2, 3);
    let wanted = Notice::PageFault { number: 7, address: 0x2_0000_1000, node: 3, engine: 0 };
    assert_eq!(Notice::read(&data(&fault)), Some(wanted));
    assert_eq!(data(&fault).len(), Notice::BYTES);
    assert_eq!(Notice::read(&data(&[3, 0, 0, 0, 0])), None, "a picture was shown");
    assert_eq!(Notice::read(&data(&[1, 0, 7])), None, "cut off");
}
