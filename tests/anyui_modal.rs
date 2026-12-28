//! rustc --edition 2021 --test tests/anyui_modal.rs
#![allow(static_mut_refs)]
#[path = "../libs/libanyui/src/dialogs/layout.rs"]
mod dialog_layout;
#[path = "../libs/libanyui/src/dialogs/typed.rs"]
mod dialog_typed;
#[path = "../libs/libanyui/src/dialogs/types.rs"]
#[allow(dead_code)]
mod dialog_types;

extern crate alloc;
#[path = "../libs/libanyui/src/modal.rs"]
mod modal;
use modal::{blocks, ModalEntry};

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

#[test]
fn a_window_that_opens_beside_a_dialog_can_be_answered() {
    // 1 has the file dialog 2, then 3 appears, as the question for updates of HandBrake.
    let dialog = |window, owner| ModalEntry { modal_win_id: window, owner_win_id: owner, overlay_id: 0 };
    let mut stack = vec![dialog(2, 1)];
    let blocked = |stack: &Vec<ModalEntry>, only| [1, 2, 3].map(|w| blocks(stack, only, w));
    assert_eq!(blocked(&stack, false), [true, false, true]);
    assert_eq!(blocked(&stack, true), [true, false, false]);
    // A dialog of the dialog.
    stack.push(dialog(3, 2));
    assert_eq!(blocked(&stack, false), [true, true, false]);
    assert_eq!(blocked(&stack, true), [true, true, false]);
    stack.clear();
    assert_eq!(blocked(&stack, false), [false; 3]);
    stack.push(ModalEntry { modal_win_id: 0, owner_win_id: 1, overlay_id: 9 });
    assert_eq!(blocked(&stack, false), [false, true, true]);
}

#[test]
fn closing_an_owner_only_collects_its_own_dialogs_once() {
    let child = |modal_win_id, owner_win_id| ModalEntry { modal_win_id, owner_win_id, overlay_id: 0 };
    let mut stack = vec![
        child(4, 2), child(2, 1), child(6, 5), child(3, 1),
        ModalEntry { modal_win_id: 0, owner_win_id: 2, overlay_id: 8 },
    ];
    let close = modal::closing(&mut stack, &[1, 1]);
    assert_eq!(close, [1, 2, 3, 4]);
    assert_eq!(stack.len(), 1);
    assert!(blocks(&stack, true, 5));
    assert_eq!(modal::closing(&mut stack, &[6]), [6]);
    assert!(stack.is_empty());
    // Reentrant callers may create a new dialog after the first was removed.
    stack.push(child(7, 5));
    assert_eq!(modal::closing(&mut stack, &[1]), [1]);
    assert!(blocks(&stack, true, 5));
}

#[test]
fn simultaneous_and_cyclic_modal_links_do_not_repeat_a_close() {
    let mut stack = vec![
        ModalEntry { modal_win_id: 2, owner_win_id: 1, overlay_id: 0 },
        ModalEntry { modal_win_id: 1, owner_win_id: 2, overlay_id: 0 },
    ];
    assert_eq!(modal::closing(&mut stack, &[1, 2]), [1, 2]);
    assert!(stack.is_empty());
}
