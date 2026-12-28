//! Callbacks of the program. They run after all events of a round were handled,
//! so a callback may change or remove any control.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::control::{Callback, Control, ControlId, self};

pub(crate) enum InputSample {
    TitleAction(u32, u32),
    Key([u32; 3]),
    Pointer(i32, i32, u32),
    Wheel(i32),
}

/// A pending callback to fire after all event processing.
pub(crate) struct PendingCallback {
    pub(crate) sample: Option<InputSample>,
    pub(crate) id: ControlId,
    pub(crate) event_type: u32,
    pub(crate) cb: Callback,
    pub(crate) userdata: u64,
}

pub(crate) fn fire_key_callback(
    controls: &[Box<dyn Control>],
    id: ControlId,
    event_type: u32,
    key: [u32; 3],
    pending: &mut Vec<PendingCallback>,
) {
    let count = pending.len();
    fire_event_callback(controls, id, event_type, pending);
    if let Some(callback) = pending.get_mut(count) {
        callback.sample = Some(InputSample::Key(key));
    }
}

pub(crate) fn fire_event_callback(
    controls: &[Box<dyn Control>],
    id: ControlId,
    event_type: u32,
    pending: &mut Vec<PendingCallback>,
) {
    if let Some(idx) = control::find_idx(controls, id) {
        if let Some(slot) = controls[idx].get_event_callback(event_type) {
            pending.push(PendingCallback {
                sample: None,
                id,
                event_type,
                cb: slot.cb,
                userdata: slot.userdata,
            });
        }
    }
}
