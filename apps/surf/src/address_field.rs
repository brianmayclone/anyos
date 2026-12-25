//! What a click into the address field selects.

use core::sync::atomic::{AtomicU32, Ordering};
use libanyui_client as ui;

/// Nothing to do when the button is released.
const IDLE: u32 = 0;
/// The field just got the keys. The press that caused it comes directly after.
const ENTERED: u32 = 1;
/// The press that entered the field is still held.
const PRESSED: u32 = 2;

static CLICK: AtomicU32 = AtomicU32::new(IDLE);
static ENTERED_AT: AtomicU32 = AtomicU32::new(0);

/// The click that enters the field selects the address, so that typing replaces
/// it. A selection made with the mouse stays, and so does the place of a click
/// into a field that already had the keys.
pub(crate) fn select_on_first_click(field: &ui::TextField) {
    field.on_focus_raw(entered, 0);
    field.on_mouse_down_raw(pressed, 0);
    field.on_mouse_up_raw(released, 0);
}

extern "C" fn entered(_: u32, _: u32, _: u64) {
    ENTERED_AT.store(anyos_std::sys::uptime_ms(), Ordering::Relaxed);
    CLICK.store(ENTERED, Ordering::Relaxed);
}

extern "C" fn pressed(_: u32, _: u32, _: u64) {
    // Both calls belong to one event. A field entered with the keyboard gets
    // its first click later.
    let age = anyos_std::sys::uptime_ms().wrapping_sub(ENTERED_AT.load(Ordering::Relaxed));
    let first = CLICK.load(Ordering::Relaxed) == ENTERED && age < 100;
    CLICK.store(if first { PRESSED } else { IDLE }, Ordering::Relaxed);
}

/// However long the button was held or the page kept the program busy.
extern "C" fn released(_: u32, _: u32, _: u64) {
    let field = &crate::state().url_field;
    if CLICK.swap(IDLE, Ordering::Relaxed) == PRESSED
        && field.selection().is_none_or(|(start, end)| start == end)
    {
        field.select_all();
    }
}
