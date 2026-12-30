use crate::events::CheckedChangedEvent;
use crate::{events, lib, Control, Widget, KIND_CHECKBOX};

leaf_control!(Checkbox, KIND_CHECKBOX);

impl Checkbox {
    pub fn new(label: &str) -> Self {
        let id = (lib().create_control)(KIND_CHECKBOX, label.as_ptr(), label.len() as u32);
        Self {
            ctrl: Control { id },
        }
    }

    /// Forward Enter to the window instead of changing the mark. Space still
    /// changes it. Older libraries return false and keep the default.
    pub fn set_pass_enter(&self, enabled: bool) -> bool {
        lib().checkbox_set_pass_enter.is_some_and(|set| set(self.ctrl.id, enabled as u32) != 0)
    }

    pub fn on_checked_changed(&self, mut f: impl FnMut(&CheckedChangedEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| {
            let checked = Control::from_id(id).get_state() != 0;
            f(&CheckedChangedEvent { id, checked });
        });
        (lib().on_change_fn)(self.ctrl.id, thunk, ud);
    }
}
