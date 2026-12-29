use crate::events::{SubmitEvent, TextChangedEvent};
use crate::{events, lib, Control, Widget, KIND_TEXTFIELD};

leaf_control!(TextField, KIND_TEXTFIELD);

impl Control {
    /// Ordered UTF-8 byte offsets, equal at the caret for an empty selection.
    /// Returns None if the control is missing or is not a text field.
    pub fn textfield_selection(&self) -> Option<(u32, u32)> {
        let mut start = 0;
        let mut end = 0;
        let ok = (lib().textfield_get_selection)(self.id, &mut start, &mut end);
        if ok != 0 {
            Some((start, end))
        } else {
            None
        }
    }

    /// Insert one printable character into the focused text field at its
    /// caret or selection. Does not dispatch key or change callbacks.
    /// Returns false if unavailable or if the field rejects the edit.
    pub fn insert_textfield_char(&self, ch: char) -> bool {
        lib().textfield_insert_char.is_some_and(|insert| insert(self.id, ch as u32) != 0)
    }
}

impl TextField {
    pub fn new() -> Self {
        let id = (lib().create_control)(KIND_TEXTFIELD, core::ptr::null(), 0);
        Self {
            ctrl: Control { id },
        }
    }

    pub fn set_placeholder(&self, text: &str) {
        (lib().textfield_set_placeholder)(self.ctrl.id, text.as_ptr(), text.len() as u32);
    }

    pub fn set_prefix_icon(&self, icon_code: u32) {
        (lib().textfield_set_prefix)(self.ctrl.id, icon_code);
    }

    pub fn set_postfix_icon(&self, icon_code: u32) {
        (lib().textfield_set_postfix)(self.ctrl.id, icon_code);
    }

    pub fn select_all(&self) {
        (lib().textfield_select_all)(self.ctrl.id);
    }

    pub fn set_read_only(&self, enabled: bool) {
        (lib().textfield_set_read_only)(self.ctrl.id, enabled as u32);
    }

    pub fn set_cursor(&self, pos: u32) {
        (lib().textfield_set_cursor)(self.ctrl.id, pos);
    }

    pub fn cursor(&self) -> u32 {
        (lib().textfield_get_cursor)(self.ctrl.id)
    }

    pub fn set_selection(&self, start: u32, end: u32) {
        (lib().textfield_set_selection)(self.ctrl.id, start, end);
    }

    pub fn selection(&self) -> Option<(u32, u32)> {
        self.ctrl.textfield_selection()
    }

    /// Reserve Tab and Shift+Tab for this field's key handler. Off by default.
    /// Without an on_key_down handler, normal focus traversal still applies.
    /// Returns false if the library lacks this option or the field is gone.
    pub fn set_capture_tab(&self, enabled: bool) -> bool {
        lib().textfield_set_capture_tab.is_some_and(|set| set(self.ctrl.id, enabled as u32) != 0)
    }

    pub fn set_password_mode(&self, enabled: bool) {
        (lib().textfield_set_password)(self.ctrl.id, enabled as u32);
    }

    /// Set the maximum text length in bytes (0 = unlimited).
    pub fn set_max_length(&self, max_len: u32) {
        (lib().textfield_set_max_length)(self.ctrl.id, max_len);
    }

    /// Progress of a task behind the text, 0 to 1000. It glides forward, never
    /// back, and fades out at 1000. None lets it fade out where it is.
    pub fn set_progress(&self, value: Option<u32>) {
        self.show_progress(value, true);
    }

    /// The field now belongs to another task, which has come this far.
    pub fn switch_progress(&self, value: Option<u32>) {
        self.show_progress(value, false);
    }

    fn show_progress(&self, value: Option<u32>, glide: bool) {
        if let Some(set) = lib().textfield_set_progress {
            set(self.ctrl.id, value.map_or(u32::MAX, |value| value.min(1000)), glide as u32);
        }
    }

    pub fn on_text_changed(&self, mut f: impl FnMut(&TextChangedEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&TextChangedEvent { id }));
        (lib().on_change_fn)(self.ctrl.id, thunk, ud);
    }

    /// Called when the user presses Enter while this field has focus.
    pub fn on_submit(&self, mut f: impl FnMut(&SubmitEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&SubmitEvent { id }));
        (lib().on_submit_fn)(self.ctrl.id, thunk, ud);
    }
}
