use crate::events::SelectionChangedEvent;
use crate::{events, lib, Container, Control, Widget, KIND_RADIO_GROUP};

container_control!(RadioGroup, KIND_RADIO_GROUP);

impl RadioGroup {
    pub fn new() -> Self {
        let id = (lib().create_control)(KIND_RADIO_GROUP, core::ptr::null(), 0);
        Self {
            container: Container {
                ctrl: Control { id },
            },
        }
    }

    /// Lay out options left to right, retaining mutual exclusion.
    pub fn horizontal() -> Self {
        let group = Self::new();
        (lib().set_orientation)(group.container.ctrl.id, crate::ORIENTATION_HORIZONTAL);
        group
    }

    pub fn on_selection_changed(&self, mut f: impl FnMut(&SelectionChangedEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| {
            let index = Control::from_id(id).get_state();
            f(&SelectionChangedEvent { id, index });
        });
        (lib().on_change_fn)(self.container.ctrl.id, thunk, ud);
    }
}
