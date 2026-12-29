use crate::events::CheckedChangedEvent;
use crate::{events, lib, Control, Widget, KIND_RADIO_BUTTON};

leaf_control!(RadioButton, KIND_RADIO_BUTTON);

impl RadioButton {
    pub fn new(label: &str) -> Self {
        let id = (lib().create_control)(KIND_RADIO_BUTTON, label.as_ptr(), label.len() as u32);
        Self {
            ctrl: Control { id },
        }
    }

    /// Forward Enter to the window instead of selecting the radio button.
    /// Space still selects it. Older libraries return false and keep the default.
    pub fn set_pass_enter(&self, enabled: bool) -> bool {
        lib().radiobutton_set_pass_enter.is_some_and(|set| set(self.ctrl.id, enabled as u32) != 0)
    }

    pub fn on_checked_changed(&self, mut f: impl FnMut(&CheckedChangedEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| {
            let checked = Control::from_id(id).get_state() != 0;
            f(&CheckedChangedEvent { id, checked });
        });
        (lib().on_change_fn)(self.ctrl.id, thunk, ud);
    }
}
