use crate::events::SelectionChangedEvent;
use crate::{events, lib, Control, Widget, KIND_SUGGESTION_LIST};

leaf_control!(SuggestionList, KIND_SUGGESTION_LIST);

/// One row: a symbol of the system, a text and a quiet remark behind it.
pub struct Suggestion<'a> {
    pub icon: &'a str,
    pub text: &'a str,
    pub remark: &'a str,
}

/// A card with suggestions below a field. The field keeps the keyboard: call
/// `step` for the arrow keys. Add it last to the window, without docking.
impl SuggestionList {
    /// The card is that much smaller than the control on both sides.
    pub const MARGIN: u32 = 14;

    pub fn new() -> Self {
        let id = (lib().create_control)(KIND_SUGGESTION_LIST, core::ptr::null(), 0);
        let list = Self { ctrl: Control { id } };
        list.ctrl.set_visible(false);
        list
    }

    /// Show these rows, or hide the card if there are none. Words of `typed`
    /// are bold. No row is chosen at first.
    pub fn show<'a>(&self, typed: &str, rows: impl Iterator<Item = Suggestion<'a>>) {
        let mut text = alloc::string::String::new();
        let mut put = |part: &str, end: Option<char>| {
            text.extend(part.chars().map(|c| if c.is_control() { ' ' } else { c }));
            text.extend(end);
        };
        put(typed, None);
        let mut any = false;
        for row in rows {
            any = true;
            put("", Some('\n'));
            put(row.icon, Some('\u{1f}'));
            put(row.text, Some('\u{1f}'));
            put(row.remark, None);
        }
        self.ctrl.set_text(&text);
        self.ctrl.set_visible(any);
    }

    pub fn chosen(&self) -> Option<usize> {
        Some(self.ctrl.get_state()).filter(|&row| row != u32::MAX).map(|row| row as usize)
    }

    /// Choose the next or previous of `rows` rows. Behind the last and before
    /// the first one no row is chosen, for what was typed.
    pub fn step(&self, down: bool, rows: usize) -> Option<usize> {
        let next = match (self.chosen(), down) {
            (None, true) => Some(0),
            (None, false) => rows.checked_sub(1),
            (Some(row), true) => Some(row + 1).filter(|&row| row < rows),
            (Some(row), false) => row.checked_sub(1),
        };
        self.ctrl.set_state(next.map_or(u32::MAX, |row| row as u32));
        next
    }

    /// A row was clicked.
    pub fn on_open(&self, mut f: impl FnMut(&SelectionChangedEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| {
            let index = Control::from_id(id).get_state();
            f(&SelectionChangedEvent { id, index });
        });
        (lib().on_click_fn)(self.ctrl.id, thunk, ud);
    }
}
