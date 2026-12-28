//! Where the pointer is: controls that hold it while a button is down, and the
//! wheel over a program that draws its own content.

use alloc::boxed::Box;

use crate::compositor;
use crate::state::AnyuiState;
use crate::control::{Control, ControlId, self};
use crate::event_loop::callbacks::{InputSample, PendingCallback};
use crate::event_loop::focus::accepts_input;

/// Captured input is scoped to the focused window. It bypasses hover,
/// hit-testing and wheel-to-click emulation, also outside the window.
pub(crate) fn captured_pointer(
    controls: &[Box<dyn Control>],
    window: ControlId,
    ev: &[u32; 5],
) -> Option<PendingCallback> {
    let canvas = controls.iter().rev().find(|c| {
        if c.kind() != control::ControlKind::Canvas
            || c.get_event_callback(control::EVENT_MOUSE_DELTA).is_none()
        {
            return false;
        }
        accepts_input(controls, window, c.id())
    })?;
    let (event_type, sample) = match ev[0] {
        compositor::EVT_MOUSE_MOVE => (control::EVENT_MOUSE_DELTA,
            InputSample::Pointer(ev[2] as i32, ev[3] as i32, 0)),
        compositor::EVT_MOUSE_SCROLL => (control::EVENT_SCROLL, InputSample::Wheel(ev[2] as i32)),
        _ => {
            let kind = if ev[0] == compositor::EVT_MOUSE_DOWN {
                control::EVENT_MOUSE_DOWN
            } else {
                control::EVENT_MOUSE_UP
            };
            (kind, InputSample::Pointer((canvas.base().w / 2) as i32,
                (canvas.base().h / 2) as i32, ev[4] & 0xff))
        }
    };
    let slot = canvas.get_event_callback(event_type)?;
    Some(PendingCallback {
        id: canvas.id(), sample: Some(sample), event_type, cb: slot.cb, userdata: slot.userdata,
    })
}

/// A locked viewport cannot move, but its canvas can contain independent
/// scrolling regions. Send only an explicitly subscribed wheel event here.
/// A synthetic button press could also activate a control in the document.
pub(crate) fn locked_viewport_wheel(
    st: &mut AnyuiState,
    parent: usize,
    target: ControlId,
    dz: i32,
) -> Option<PendingCallback> {
    let view = control::cast_ref::<crate::controls::scroll_view::ScrollView>(
        &st.controls[parent], control::ControlKind::ScrollView,
    )?;
    if view.vertical_bar_rect().is_some() {
        return None;
    }
    let idx = control::find_idx(&st.controls, target)?;
    canvas_wheel(st, idx, dz)
}

/// A canvas may have moved or been replaced under a stationary pointer.
pub(crate) fn canvas_wheel(st: &mut AnyuiState, idx: usize, dz: i32) -> Option<PendingCallback> {
    let target = st.controls[idx].id();
    let (ax, ay) = control::abs_position(&st.controls, target);
    let canvas = control::cast_mut::<crate::controls::canvas::Canvas>(
        &mut st.controls[idx], control::ControlKind::Canvas,
    )?;
    canvas.last_wheel_dz = dz;
    let slot = canvas.get_event_callback(control::EVENT_SCROLL)?;
    canvas.last_mouse_x = st.last_mouse_x - ax;
    canvas.last_mouse_y = st.last_mouse_y - ay;
    Some(PendingCallback {
        id: target,
        event_type: control::EVENT_SCROLL,
        sample: Some(InputSample::Canvas(canvas.pointer_sample())),
        cb: slot.cb,
        userdata: slot.userdata,
    })
}

pub(crate) fn is_point_in_control(controls: &[Box<dyn Control>], id: ControlId, px: i32, py: i32) -> bool {
    let (ax, ay) = control::abs_position(controls, id);
    if let Some(idx) = control::find_idx(controls, id) {
        let (w, h) = controls[idx].size();
        px >= ax && py >= ay && px < ax + w as i32 && py < ay + h as i32
    } else {
        false
    }
}
