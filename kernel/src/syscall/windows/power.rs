//! Power requests of Windows programs, PowerCreateRequest and
//! SetThreadExecutionState.
use super::handles::{self, Object};
use crate::drivers::awake::{self, Request, DISPLAY, SYSTEM};
use alloc::sync::Arc;

pub(super) const SERVICE: u32 = 0x0321;
const CREATE: u64 = 0;
const SET: u64 = 1;
const CLEAR: u64 = 2;
const THREAD: u64 = 3;
const CONTINUOUS: u32 = 0x8000_0000;
const AWAY: u32 = 0x40;

// Display, system, away mode, execution. The last two let the system look
// asleep while the program goes on. anyOS has no such state and stays awake.
fn kinds(kind: u64) -> Option<u32> {
    match kind {
        0 => Some(DISPLAY),
        1..=3 => Some(SYSTEM),
        _ => None,
    }
}

/// A handle, 1 or the previous thread state. The error code otherwise.
pub(super) fn dispatch(op: u64, a: u64, b: u64) -> Result<u64, u32> {
    if op == CREATE {
        let handle = handles::open(Object::Power(Arc::new(Request::default())));
        return if handle == 0 { Err(4) } else { Ok(handle) };
    }
    if op == THREAD {
        // ES_SYSTEM_REQUIRED is 1 and ES_DISPLAY_REQUIRED is 2.
        let flags = a as u32;
        if flags & !(CONTINUOUS | AWAY | 3) != 0 || (flags & AWAY != 0 && flags & CONTINUOUS == 0) {
            return Err(87);
        }
        let mut wanted = 0;
        if flags & 2 != 0 {
            wanted |= DISPLAY;
        }
        if flags & (1 | AWAY) != 0 {
            wanted |= SYSTEM;
        }
        if flags & CONTINUOUS == 0 {
            awake::touch(wanted);
        }
        return handles::thread_state(flags, wanted).map(u64::from).ok_or(8);
    }
    let Some(Object::Power(request)) = handles::lookup(a) else {
        return Err(6);
    };
    let kinds = kinds(b).ok_or(87u32)?;
    match op {
        SET => request.set(kinds),
        CLEAR if request.clear(kinds) => {}
        _ => return Err(87),
    }
    Ok(1)
}
