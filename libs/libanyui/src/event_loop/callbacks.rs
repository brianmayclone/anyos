//! Callbacks of the program. They run after all events of a round were handled,
//! so a callback may change or remove any control.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::control;
use crate::control::{Callback, Control, ControlId};
use crate::state::AnyuiState;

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

/// Callbacks of the timers that are due.
pub(crate) fn collect_timers(st: &mut AnyuiState, pending_cbs: &mut Vec<PendingCallback>) {
    let now = crate::syscall::uptime_ms();
    for slot in &mut st.timers.slots {
        if now.wrapping_sub(slot.last_fired_ms) >= slot.interval_ms {
            pending_cbs.push(PendingCallback {
                sample: None,
                id: slot.id,
                event_type: 0,
                cb: slot.callback,
                userdata: slot.userdata,
            });
            slot.last_fired_ms = now;
        }
    }
}

/// Runs the callbacks of this round. Nothing of the state is borrowed here,
/// because a callback may call any function of the library.
pub(crate) fn run_callbacks(pending_cbs: Vec<PendingCallback>) {
    for pcb in pending_cbs {
        // A batch can include down, several deltas and up. Restore the
        // sample for each callback without holding a borrow across the FFI.
        match pcb.sample {
            Some(InputSample::TitleAction(action, generation)) => {
                // A previous callback in this same batch may have replaced
                // the entire bar (or closed the window).
                let st = crate::state();
                let Some(i) = st.windows.iter().position(|w| *w == pcb.id) else { continue };
                if st.comp_windows[i].title_bar.generation == generation {
                    (pcb.cb)(pcb.id, action, pcb.userdata);
                }
                continue;
            }
            Some(InputSample::Key([key, ch, mods])) => {
                let st = crate::state();
                st.last_keycode = key;
                st.last_char_code = ch;
                st.last_modifiers = mods;
            }
            Some(sample) => {
                let st = crate::state();
                let Some(i) = control::find_idx(&st.controls, pcb.id) else { continue };
                let Some(canvas) = control::cast_mut::<crate::controls::canvas::Canvas>(
                    &mut st.controls[i], control::ControlKind::Canvas,
                ) else { continue };
                match sample {
                    InputSample::Pointer(x, y, button) => {
                        canvas.last_mouse_x = x;
                        canvas.last_mouse_y = y;
                        canvas.mouse_button = button;
                    }
                    InputSample::Wheel(dz) => canvas.last_wheel_dz = dz,
                    InputSample::Key(_) | InputSample::TitleAction(..) => unreachable!(),
                }
            }
            None => {}
        }
        (pcb.cb)(pcb.id, pcb.event_type, pcb.userdata);
    }
}
