//! Callbacks of the program. They run after all events of a round were handled,
//! so a callback may change or remove any control.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::control;
use crate::control::{Callback, Control, ControlId};
use crate::state::AnyuiState;
use crate::controls::canvas::{Canvas, PointerSample};

pub(crate) enum InputSample {
    TitleAction(u32, u32),
    Key([u32; 3]),
    Canvas(PointerSample),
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
            let sample = match event_type {
                control::EVENT_MOUSE_DOWN | control::EVENT_MOUSE_UP | control::EVENT_MOUSE_MOVE
                | control::EVENT_CLICK | control::EVENT_DOUBLE_CLICK | control::EVENT_SCROLL => {
                    control::cast_ref::<Canvas>(&controls[idx], control::ControlKind::Canvas)
                        .map(|canvas| InputSample::Canvas(canvas.pointer_sample()))
                }
                _ => None,
            };
            pending.push(PendingCallback {
                sample,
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
                if pcb.event_type == control::EVENT_KEY && key == control::KEY_TAB
                    && mods & !control::MOD_SHIFT == 0
                {
                    st.deferred.callback = Some(pcb.id);
                    (pcb.cb)(pcb.id, pcb.event_type, pcb.userdata);
                    super::deferred::finish(crate::state());
                    continue;
                }
            }
            Some(sample) => {
                let Some(canvas) = callback_canvas(crate::state(), pcb.id) else { continue };
                let input = match sample {
                    InputSample::Canvas(input) => input,
                    InputSample::Pointer(x, y, button) => {
                        canvas.last_mouse_x = x;
                        canvas.last_mouse_y = y;
                        canvas.mouse_button = button;
                        canvas.pointer_sample()
                    }
                    InputSample::Wheel(dz) => {
                        canvas.last_wheel_dz = dz;
                        canvas.pointer_sample()
                    }
                    InputSample::Key(_) | InputSample::TitleAction(..) => unreachable!(),
                };
                let previous = canvas.callback_input.replace(input);
                (pcb.cb)(pcb.id, pcb.event_type, pcb.userdata);
                // The callback can dispatch nested events or remove its own canvas.
                if let Some(canvas) = callback_canvas(crate::state(), pcb.id) {
                    canvas.callback_input = previous;
                }
                continue;
            }
            None => {}
        }
        (pcb.cb)(pcb.id, pcb.event_type, pcb.userdata);
    }
}

fn callback_canvas(st: &mut AnyuiState, id: ControlId) -> Option<&mut Canvas> {
    let i = control::find_idx(&st.controls, id)?;
    control::cast_mut::<Canvas>(&mut st.controls[i], control::ControlKind::Canvas)
}
