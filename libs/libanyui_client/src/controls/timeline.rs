use crate::{events, lib, Control, Widget, KIND_TIMELINE};

leaf_control!(Timeline, KIND_TIMELINE);

/// Something that happened in a row of a `Timeline`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimelineItem {
    /// Microseconds.
    pub start: u64,
    pub end: u64,
    pub row: u32,
    /// ARGB, 0 for the accent colour.
    pub color: u32,
    /// Per cent of the row. Bars begin at its bottom.
    pub height: u32,
    /// Index of a name, or `Timeline::NONE`.
    pub name: u32,
}

/// Rows of bars along a common time axis. The wheel with Ctrl zooms and with
/// Shift moves, dragging a part shows it alone, dragging the axis moves, and a
/// double click shows everything again.
impl Timeline {
    pub const NONE: u32 = u32::MAX;

    pub fn new() -> Self {
        let id = (lib().create_control)(KIND_TIMELINE, core::ptr::null(), 0);
        Self { ctrl: Control { id } }
    }

    /// Replace everything. `length` is the end of the time axis.
    pub fn set_data(&self, items: &[TimelineItem], rows: &[&str], names: &[&str], length: u64) {
        let (rows, names) = (rows.join("\n"), names.join("\n"));
        if let Some(set) = lib().timeline_set_data {
            set(self.ctrl.id, items.as_ptr(), items.len() as u32, rows.as_ptr(), rows.len() as u32, names.as_ptr(), names.len() as u32, length);
        }
    }

    /// Width of the names of the rows.
    pub fn set_head_width(&self, width: u32) {
        if let Some(set) = lib().timeline_set_head {
            set(self.ctrl.id, width);
        }
    }

    pub fn show(&self, from: u64, to: u64) {
        if let Some(show) = lib().timeline_show {
            show(self.ctrl.id, from, to);
        }
    }

    /// The shown part.
    pub fn shown(&self) -> (u64, u64) {
        let (mut from, mut to) = (0, 0);
        if let Some(get) = lib().timeline_get {
            get(self.ctrl.id, &mut from, &mut to);
        }
        (from, to)
    }

    /// Index of the item under the pointer.
    pub fn hovered(&self) -> Option<usize> {
        let null = core::ptr::null_mut();
        lib().timeline_get.map(|get| get(self.ctrl.id, null, null)).filter(|i| *i != Self::NONE).map(|i| i as usize)
    }

    /// Index of the item that was clicked last.
    pub fn selected(&self) -> Option<usize> {
        Some(self.ctrl.get_state()).filter(|i| *i != Self::NONE).map(|i| i as usize)
    }

    /// Another part is shown.
    pub fn on_shown_changed(&self, mut f: impl FnMut((u64, u64)) + 'static) {
        let this = *self;
        let (thunk, ud) = events::register(move |_, _| f(this.shown()));
        (lib().on_change_fn)(self.ctrl.id, thunk, ud);
    }

    /// The pointer moves, see `hovered`.
    pub fn on_pointed(&self, mut f: impl FnMut() + 'static) {
        let (thunk, ud) = events::register(move |_, _| f());
        (lib().on_event_fn)(self.ctrl.id, crate::EVENT_MOUSE_MOVE, thunk, ud);
    }

    /// Something was clicked, see `selected`.
    pub fn on_selected(&self, mut f: impl FnMut() + 'static) {
        let (thunk, ud) = events::register(move |_, _| f());
        (lib().on_click_fn)(self.ctrl.id, thunk, ud);
    }
}
