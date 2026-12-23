//! Marshaller — cross-thread UI access via a dispatch queue.
//!
//! Worker threads cannot directly modify UI controls (the global AnyuiState
//! is not thread-safe). Instead, they push `UiCommand`s into a lock-free
//! ring buffer, which the main event loop drains at the start of each frame.
//!
//! # Usage
//! ```ignore
//! // From worker thread:
//! anyui_marshal_set_text(label_id, text_ptr, text_len);
//! anyui_marshal_set_visible(label_id, 1);
//! anyui_marshal_dispatch(my_callback, my_data);
//! ```

use crate::control::ControlId;

/// Maximum number of pending commands in the marshal queue.
const QUEUE_SIZE: usize = 256;

/// A buffered UI command from a worker thread.
#[derive(Clone, Copy)]
pub struct UiCommand {
    pub target_id: ControlId,
    pub kind: UiCommandKind,
}

/// The kind of UI modification to apply.
#[derive(Clone, Copy)]
pub enum UiCommandKind {
    /// Set the text of a control. Text is stored inline (max 128 bytes).
    SetText { buf: [u8; 128], len: u32 },
    /// Set the color of a control.
    SetColor { color: u32 },
    /// Set the state value of a control.
    SetState { value: u32 },
    /// Set visibility.
    SetVisible { visible: bool },
    /// Set position.
    SetPosition { x: i32, y: i32 },
    /// Set size.
    SetSize { w: u32, h: u32 },
    /// Execute an arbitrary callback on the UI thread.
    Dispatch {
        callback: extern "C" fn(u64),
        userdata: u64,
    },
}

mod queue;
static QUEUE: queue::Queue<UiCommand, QUEUE_SIZE> = queue::Queue::new();

fn marshal_push(cmd: UiCommand) {
    if let Ok(Some((channel, sub))) = QUEUE.push(cmd) {
        // A zero event has no window target. It only interrupts the wait.
        // If it races the wait syscall the event bus retains it in the inbox.
        libsyscall::evt_chan_emit_to(channel, sub, &[0; 5]);
    }
}

/// A command queued during the previous frame must run before we block.
pub(super) fn wait(channel: u32, sub: u32, timeout_ms: u32) {
    if QUEUE.prepare_wait((channel, sub)) {
        crate::syscall::evt_chan_wait(channel, sub, timeout_ms);
        QUEUE.end_wait();
    }
}

/// Drain all pending marshal commands and apply them to UI state.
/// Called at the start of each `run_once()` frame on the main thread.
/// Commands queued by the callbacks run in the next frame, so work that
/// splits itself up leaves room for input and drawing.
pub fn drain(st: &mut crate::AnyuiState) {
    for _ in 0..QUEUE.len() {
        let Some(cmd) = QUEUE.pop() else { break };
        match cmd.kind {
            UiCommandKind::SetText { buf, len } => {
                let text = &buf[..len as usize];
                if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == cmd.target_id) {
                    ctrl.set_text(text);
                }
            }
            UiCommandKind::SetColor { color } => {
                if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == cmd.target_id) {
                    ctrl.set_color(color);
                }
            }
            UiCommandKind::SetState { value } => {
                if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == cmd.target_id) {
                    ctrl.set_state(value);
                }
            }
            UiCommandKind::SetVisible { visible } => {
                if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == cmd.target_id) {
                    ctrl.set_visible(visible);
                }
            }
            UiCommandKind::SetPosition { x, y } => {
                if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == cmd.target_id) {
                    ctrl.set_position(x, y);
                }
            }
            UiCommandKind::SetSize { w, h } => {
                if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == cmd.target_id) {
                    ctrl.set_size(w, h);
                }
            }
            UiCommandKind::Dispatch { callback, userdata } => {
                (callback)(userdata);
            }
        }
    }
}

// ── Exported C API (callable from worker threads) ───────────────────

#[no_mangle]
pub extern "C" fn anyui_marshal_set_text(id: ControlId, text: *const u8, len: u32) {
    let mut buf = [0u8; 128];
    let copy_len = (len as usize).min(128);
    if !text.is_null() && copy_len > 0 {
        unsafe {
            core::ptr::copy_nonoverlapping(text, buf.as_mut_ptr(), copy_len);
        }
    }
    marshal_push(UiCommand {
        target_id: id,
        kind: UiCommandKind::SetText {
            buf,
            len: copy_len as u32,
        },
    });
}

#[no_mangle]
pub extern "C" fn anyui_marshal_set_color(id: ControlId, color: u32) {
    marshal_push(UiCommand {
        target_id: id,
        kind: UiCommandKind::SetColor { color },
    });
}

#[no_mangle]
pub extern "C" fn anyui_marshal_set_state(id: ControlId, value: u32) {
    marshal_push(UiCommand {
        target_id: id,
        kind: UiCommandKind::SetState { value },
    });
}

#[no_mangle]
pub extern "C" fn anyui_marshal_set_visible(id: ControlId, visible: u32) {
    marshal_push(UiCommand {
        target_id: id,
        kind: UiCommandKind::SetVisible {
            visible: visible != 0,
        },
    });
}

#[no_mangle]
pub extern "C" fn anyui_marshal_set_position(id: ControlId, x: i32, y: i32) {
    marshal_push(UiCommand {
        target_id: id,
        kind: UiCommandKind::SetPosition { x, y },
    });
}

#[no_mangle]
pub extern "C" fn anyui_marshal_set_size(id: ControlId, w: u32, h: u32) {
    marshal_push(UiCommand {
        target_id: id,
        kind: UiCommandKind::SetSize { w, h },
    });
}

#[no_mangle]
pub extern "C" fn anyui_marshal_dispatch(callback: extern "C" fn(u64), userdata: u64) {
    marshal_push(UiCommand {
        target_id: 0,
        kind: UiCommandKind::Dispatch { callback, userdata },
    });
}
