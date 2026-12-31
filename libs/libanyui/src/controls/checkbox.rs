use crate::control::{
    prepare_render, Control, ControlBase, ControlKind, EventResponse, TextControlBase,
};

pub struct Checkbox {
    pub(crate) text_base: TextControlBase,
    pub(crate) pass_enter: bool,
    motion: crate::motion::Tween,
}

impl Checkbox {
    pub fn new(mut text_base: TextControlBase) -> Self {
        super::chrome::fit_choice_caption(&mut text_base);
        Self {
            text_base,
            pass_enter: false,
            motion: Default::default(),
        }
    }
}

impl Control for Checkbox {
    fn base(&self) -> &ControlBase {
        &self.text_base.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.text_base.base
    }
    fn text_base(&self) -> Option<&crate::control::TextControlBase> {
        Some(&self.text_base)
    }
    fn text_base_mut(&mut self) -> Option<&mut crate::control::TextControlBase> {
        Some(&mut self.text_base)
    }
    fn kind(&self) -> ControlKind {
        ControlKind::Checkbox
    }

    fn advance_motion(&mut self, now: u32) -> crate::motion::Step {
        let b = &self.text_base.base;
        self.motion
            .advance(now, b.state != 0, if b.disabled { 0 } else { 112 })
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;
        let ctx = prepare_render(b, ax, ay);
        let amount = self.motion.value(b.state != 0);
        super::chrome::draw_choice(surface, &self.text_base, ctx, amount, false);
    }

    fn is_interactive(&self) -> bool {
        !self.text_base.base.disabled
    }

    fn handle_click(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        self.text_base.base.state = if self.text_base.base.state != 0 { 0 } else { 1 };
        EventResponse::CHANGED
    }

    fn handle_key_down(&mut self, keycode: u32, _char_code: u32, _modifiers: u32) -> EventResponse {
        if keycode == crate::control::KEY_SPACE
            || (keycode == crate::control::KEY_ENTER && !self.pass_enter)
        {
            self.text_base.base.state = if self.text_base.base.state != 0 { 0 } else { 1 };
            EventResponse::CHANGED
        } else {
            EventResponse::IGNORED
        }
    }
}
