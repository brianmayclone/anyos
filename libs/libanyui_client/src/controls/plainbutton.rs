use crate::events::ClickEvent;
use crate::icon::IconType;
use crate::{events, lib, Control, Widget, KIND_PLAIN_BUTTON};

leaf_control!(PlainButton, KIND_PLAIN_BUTTON);

impl PlainButton {
    /// Create a new borderless plain button (no background, icon-only).
    pub fn new(text: &str) -> Self {
        let id = (lib().create_control)(KIND_PLAIN_BUTTON, text.as_ptr(), text.len() as u32);
        Self {
            ctrl: Control { id },
        }
    }

    /// Set a system SVG icon by name from ico.pak.
    pub fn set_system_icon(&self, name: &str, icon_type: IconType, color: u32, size: u32) {
        if let Some(set) = lib().iconbutton_set_symbol {
            let filled = icon_type == IconType::Filled;
            return set(self.ctrl.id, name.as_ptr(), name.len() as u32, filled as u32, color, size);
        }
        // The button draws the pixels as they are, so they have to be physical.
        let size = crate::dpi::scale_size(size, crate::theme::get_scale_factor());
        if let Some(icon) = crate::icon::Icon::system(name, icon_type, color, size) {
            (lib().iconbutton_set_pixels)(
                self.ctrl.id,
                icon.pixels.as_ptr(),
                icon.width,
                icon.height,
            );
        }
    }

    /// Set raw ARGB pixel data as the icon.
    pub fn set_pixels(&self, pixels: &[u32], w: u32, h: u32) {
        (lib().iconbutton_set_pixels)(self.ctrl.id, pixels.as_ptr(), w, h);
    }

    /// Set which built-in pixel-art icon to display (legacy compatibility).
    pub fn set_icon(&self, icon_id: u32) {
        self.ctrl.set_state(icon_id);
    }

    /// Puts symbol and text to the left edge, for buttons that stand below each other.
    pub fn set_left_aligned(&self, left: bool) {
        self.set_state(left as u32);
    }

    pub fn on_click(&self, mut f: impl FnMut(&ClickEvent) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(&ClickEvent { id }));
        (lib().on_click_fn)(self.ctrl.id, thunk, ud);
    }
}
