//! Callbacks for events of controls and the last key.

use crate::control;
use crate::control::{Callback, ControlId};
use crate::state::state;

/// Register a callback for a specific event type on a control.
///
/// Event types: EVENT_CLICK=1, EVENT_CHANGE=2, EVENT_KEY=3, EVENT_FOCUS=4,
/// EVENT_BLUR=5, EVENT_CLOSE=6, EVENT_RESIZE=7, EVENT_SCROLL=8,
/// EVENT_DRAG=9, EVENT_CONTEXT_MENU=10, EVENT_DOUBLE_CLICK=11,
/// EVENT_MOUSE_ENTER=12, EVENT_MOUSE_LEAVE=13, EVENT_MOUSE_DOWN=14,
/// EVENT_MOUSE_UP=15, EVENT_MOUSE_MOVE=16, EVENT_DRAG_START=21,
/// EVENT_DRAG_ENTER=22, EVENT_DRAG_LEAVE=23, EVENT_DROP=24,
/// EVENT_DRAG_END=25, EVENT_CLOSE_REQUEST=26 (client owns close decision)
#[no_mangle]
pub extern "C" fn anyui_on_event(id: ControlId, event_type: u32, cb: Callback, userdata: u64) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        ctrl.set_event_callback(event_type, cb, userdata);
    }
}

// Convenience wrappers (backward compat)
#[no_mangle]
pub extern "C" fn anyui_on_click(id: ControlId, cb: Callback, userdata: u64) {
    anyui_on_event(id, control::EVENT_CLICK, cb, userdata);
}

#[no_mangle]
pub extern "C" fn anyui_on_change(id: ControlId, cb: Callback, userdata: u64) {
    anyui_on_event(id, control::EVENT_CHANGE, cb, userdata);
}

#[no_mangle]
pub extern "C" fn anyui_on_submit(id: ControlId, cb: Callback, userdata: u64) {
    anyui_on_event(id, control::EVENT_SUBMIT, cb, userdata);
}

/// Query the last key event info. Returns keycode, char_code, modifiers via out pointers.
/// Call this from inside a KEY event callback to get the key that was pressed.
#[no_mangle]
pub extern "C" fn anyui_get_key_info(
    out_keycode: *mut u32,
    out_char_code: *mut u32,
    out_modifiers: *mut u32,
) {
    let st = state();
    if !out_keycode.is_null() {
        unsafe {
            *out_keycode = st.last_keycode;
        }
    }
    if !out_char_code.is_null() {
        unsafe {
            *out_char_code = st.last_char_code;
        }
    }
    if !out_modifiers.is_null() {
        unsafe {
            *out_modifiers = st.last_modifiers;
        }
    }
}
