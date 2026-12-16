//! rustc --edition 2021 --test tests/anyui_modal.rs
#![allow(static_mut_refs)]
#[path = "../libs/libanyui/src/dialogs/layout.rs"]
mod dialog_layout;

pub type Callback = extern "C" fn(u32, u32, u64);
#[path = "../libs/libanyui_client/src/events/registry.rs"]
mod registry;
use std::{cell::Cell, rc::Rc};

#[test]
fn nested_timers_skip_only_the_running_callback() {
    let count = Rc::new(Cell::new(0));
    let calls = count.clone();
    let (other, other_id) = registry::register(move |_, _| calls.set(calls.get() + 1));
    let timer = Rc::new(Cell::new(0));
    let id = timer.clone();
    let (tick, tick_id) = registry::register(move |win, ev| {
        // Modal loops can create more widgets and dispatch events in them.
        for _ in 0..128 {
            registry::register(|_, _| {});
        }
        registry::closure_thunk(win, ev, id.get());
        other(win, ev, other_id);
    });
    timer.set(tick_id);
    tick(1, 2, tick_id);
    tick(1, 2, tick_id);
    assert_eq!(count.get(), 2);
}
