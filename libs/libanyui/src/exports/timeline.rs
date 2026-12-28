//! The timeline of a film or sound.

use crate::{control, controls};
use crate::control::{ControlId, ControlKind};
use crate::state::state;

fn with_timeline<R>(id: ControlId, f: impl FnOnce(&mut controls::timeline::Timeline) -> R) -> Option<R> {
    let ctrl = state().controls.iter_mut().find(|c| c.id() == id)?;
    control::cast_mut::<controls::timeline::Timeline>(ctrl, ControlKind::Timeline).map(f)
}

/// Replace everything. `rows` and `names` are separated by line feeds.
#[no_mangle]
pub extern "C" fn anyui_timeline_set_data(
    id: ControlId,
    items: *const controls::timeline::Item,
    count: u32,
    rows: *const u8,
    rows_len: u32,
    names: *const u8,
    names_len: u32,
    length: u64,
) {
    fn list<'a, T>(at: *const T, count: u32) -> &'a [T] {
        if at.is_null() || count == 0 { &[] } else { unsafe { core::slice::from_raw_parts(at, count as usize) } }
    }
    with_timeline(id, |t| t.set_data(list(items, count), list(rows, rows_len), list(names, names_len), length));
}

/// Width of the names of the rows, in logical pixels.
#[no_mangle]
pub extern "C" fn anyui_timeline_set_head(id: ControlId, width: u32) {
    with_timeline(id, |t| t.set_head(width));
}

/// Show only a part.
#[no_mangle]
pub extern "C" fn anyui_timeline_show(id: ControlId, from: u64, to: u64) {
    with_timeline(id, |t| t.show(from, to));
}

/// The shown part. Returns the item under the pointer, or `u32::MAX`.
#[no_mangle]
pub extern "C" fn anyui_timeline_get(id: ControlId, from: *mut u64, to: *mut u64) -> u32 {
    let Some((view, hovered)) = with_timeline(id, |t| (t.view, t.hovered())) else { return u32::MAX };
    for (at, value) in [(from, view.1), (to, view.2)] {
        if !at.is_null() {
            unsafe { *at = value };
        }
    }
    hovered
}
