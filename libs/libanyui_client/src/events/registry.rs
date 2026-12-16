//! Closure registry for the single-threaded UI event loop.
extern crate alloc;

use alloc::boxed::Box;
use alloc::vec::Vec;

type AnyHandler = Box<dyn FnMut(u32, u32)>; // (control_id, event_type)

static mut HANDLERS: Option<Vec<Option<AnyHandler>>> = None;

fn handlers() -> &'static mut Vec<Option<AnyHandler>> {
    unsafe { HANDLERS.get_or_insert_with(Vec::new) }
}

/// FFI thunk: dispatches to the registered closure at `HANDLERS[userdata]`.
pub(crate) extern "C" fn closure_thunk(id: u32, event_type: u32, userdata: u64) {
    let idx = userdata as usize;
    // A native modal dialog runs a nested event loop. Keep no mutable
    // borrow into the registry during callbacks, which can register other
    // handlers. A running FnMut cannot also service a nested timer tick.
    let active = handlers().get_mut(idx).and_then(Option::take);
    if let Some(mut handler) = active {
        handler(id, event_type);
        handlers()[idx] = Some(handler);
    }
}

/// Register a closure, returning the (thunk, userdata) pair for FFI registration.
pub(crate) fn register(f: impl FnMut(u32, u32) + 'static) -> (crate::Callback, u64) {
    let idx = handlers().len();
    handlers().push(Some(Box::new(f)));
    (closure_thunk, idx as u64)
}
