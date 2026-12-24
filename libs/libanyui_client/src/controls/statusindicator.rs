use crate::{lib, Control, Mark, Widget, KIND_STATUS_INDICATOR};

leaf_control!(StatusIndicator, KIND_STATUS_INDICATOR);

impl StatusIndicator {
    pub fn new(label: &str) -> Self {
        let id = (lib().create_control)(KIND_STATUS_INDICATOR, label.as_ptr(), label.len() as u32);
        Self {
            ctrl: Control { id },
        }
    }

    /// Change symbol and text together. `Mark::None` shows a grey dot.
    pub fn set(&self, mark: Mark, text: &str) {
        self.set_state(mark as u32);
        self.set_text(text);
    }
}
