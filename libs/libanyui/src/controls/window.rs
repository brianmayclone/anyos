use crate::control::{
    Callback, CallbackSlot, Control, ControlBase, ControlKind, TextControlBase, EVENT_THEME_CHANGED,
};

pub struct Window {
    pub(crate) tb: TextControlBase,
    // Theme callbacks are window-wide. Avoid adding a slot to every child.
    on_theme_changed: Option<CallbackSlot>,
}

impl Window {
    pub fn new(base: ControlBase) -> Self {
        Self {
            tb: TextControlBase::new(base),
            on_theme_changed: None,
        }
    }

    pub fn new_with_title(base: ControlBase, title: &[u8]) -> Self {
        Self {
            tb: TextControlBase::new(base).with_text(title),
            on_theme_changed: None,
        }
    }
}

impl Control for Window {
    fn set_event_callback(&mut self, event_type: u32, cb: Callback, userdata: u64) {
        if event_type == EVENT_THEME_CHANGED {
            self.on_theme_changed = Some(CallbackSlot { cb, userdata });
        } else {
            self.tb.base.set_callback(event_type, cb, userdata);
        }
    }

    fn get_event_callback(&self, event_type: u32) -> Option<CallbackSlot> {
        if event_type == EVENT_THEME_CHANGED {
            self.on_theme_changed
        } else {
            self.tb.base.get_callback(event_type)
        }
    }

    fn base(&self) -> &ControlBase {
        &self.tb.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.tb.base
    }
    fn kind(&self) -> ControlKind {
        ControlKind::Window
    }
    fn text_base(&self) -> Option<&TextControlBase> {
        Some(&self.tb)
    }
    fn text_base_mut(&mut self) -> Option<&mut TextControlBase> {
        Some(&mut self.tb)
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = self.base();
        let p = crate::draw::scale_bounds(ax, ay, b.x, b.y, b.w, b.h);
        let bg = if b.color_set {
            b.color
        } else {
            crate::theme::colors().window_bg
        };
        if (bg >> 24) != 0 {
            crate::draw::fill_rect(surface, p.x, p.y, p.w, p.h, bg);
        }
    }
}
