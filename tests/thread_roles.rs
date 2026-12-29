//! A role outlives the thread that has it, and only an ended one loses it.
#[path = "../kernel/src/sync/role.rs"]
mod role;
use role::Role;
use std::sync::{atomic::{AtomicUsize, Ordering}, Barrier, Mutex};

static ENDED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
std::thread_local!(static ME: std::cell::Cell<u32> = const { std::cell::Cell::new(0) });
std::thread_local!(static MEANWHILE: std::cell::Cell<Option<fn()>> = const { std::cell::Cell::new(None) });

mod task {
    pub mod scheduler {
        pub fn pinned_current_tid() -> u32 {
            crate::ME.get()
        }
        pub fn has_ended(tid: u32) -> bool {
            let ended = crate::ENDED.lock().unwrap().contains(&tid);
            if let Some(run) = crate::MEANWHILE.take() {
                run();
            }
            ended
        }
    }
}

/// What a thread that is ended from outside does with its role
fn end(held: role::Held, tid: u32) {
    std::mem::forget(held);
    ENDED.lock().unwrap().push(tid);
}

#[test]
fn one_at_a_time() {
    static ROLE: Role = Role::new();
    assert!(ROLE.try_enter().is_none(), "not a thread");
    ME.set(10);
    let held = ROLE.try_enter().unwrap();
    assert!(!held.taken_over);
    assert!(ROLE.try_enter().is_none(), "the same thread again");
    ME.set(11);
    assert!(ROLE.try_enter().is_none(), "somebody else has it");
    drop(held);
    assert!(!ROLE.try_enter().unwrap().taken_over);
}

#[test]
fn an_ended_thread_loses_it() {
    static ROLE: Role = Role::new();
    ME.set(20);
    end(ROLE.try_enter().unwrap(), 20);
    ME.set(21);
    let held = ROLE.try_enter().unwrap();
    assert!(held.taken_over);
    ME.set(22);
    assert!(ROLE.try_enter().is_none());
    drop(held);
    assert!(!ROLE.try_enter().unwrap().taken_over);
}

#[test]
fn a_number_that_is_in_use_again_keeps_it() {
    static ROLE: Role = Role::new();
    ME.set(30);
    end(ROLE.try_enter().unwrap(), 30);
    ENDED.lock().unwrap().retain(|tid| *tid != 30);
    ME.set(31);
    assert!(ROLE.try_enter().is_none());
}

#[test]
fn a_new_owner_with_the_same_number_keeps_it() {
    static ROLE: Role = Role::new();
    ME.set(40);
    end(ROLE.try_enter().unwrap(), 40);
    ME.set(41);
    // Between the check and the takeover
    MEANWHILE.set(Some(|| {
        ME.set(42);
        drop(ROLE.try_enter().unwrap());
        ME.set(40);
        std::mem::forget(ROLE.try_enter().unwrap());
        ME.set(41);
    }));
    assert!(ROLE.try_enter().is_none());
}

#[test]
fn only_one_takes_it_over() {
    for round in 0..500 {
        let role = Role::new();
        let first = 1000 + round * 10;
        ME.set(first);
        end(role.try_enter().unwrap(), first);
        let (inside, taken, start) = (AtomicUsize::new(0), AtomicUsize::new(0), Barrier::new(4));
        std::thread::scope(|s| {
            for i in 1..=4 {
                let (role, inside, taken, start) = (&role, &inside, &taken, &start);
                s.spawn(move || {
                    ME.set(first + i);
                    start.wait();
                    if let Some(held) = role.try_enter() {
                        assert_eq!(inside.fetch_add(1, Ordering::SeqCst), 0);
                        taken.fetch_add(held.taken_over.into(), Ordering::SeqCst);
                        std::thread::yield_now();
                        inside.fetch_sub(1, Ordering::SeqCst);
                    }
                });
            }
        });
        assert_eq!(taken.into_inner(), 1);
    }
}
