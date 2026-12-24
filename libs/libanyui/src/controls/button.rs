use crate::control::{Control, ControlBase, ControlKind, EventResponse, TextControlBase};

pub struct Button {
    pub(crate) text_base: TextControlBase,
    motion: crate::motion::Interaction,
    pressed: bool,
}

impl Button {
    pub fn new(text_base: TextControlBase) -> Self {
        Self {
            text_base,
            motion: Default::default(),
            pressed: false,
        }
    }

    fn current_size(&self) -> (u32, u32) {
        let b = &self.text_base.base;
        let w = if b.auto_size {
            let style = self.text_base.text_style;
            let (tw, _) =
                crate::draw::measure_text_ex(&self.text_base.text, style.font_id, style.font_size);
            (tw + super::mark::advance(b.style.mark, style.font_size) + 34).min(0xFFFF)
        } else {
            b.w
        };
        (w, b.h)
    }
}

impl Control for Button {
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
        ControlKind::Button
    }

    fn advance_motion(&mut self, now: u32) -> crate::motion::Step {
        let b = &self.text_base.base;
        self.motion
            .advance(now, b.hovered, self.pressed, b.disabled)
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;
        let (button_w, button_h) = self.current_size();
        let p = crate::draw::scale_bounds(ax, ay, b.x, b.y, button_w, button_h);
        let (x, y, w, h) = (p.x, p.y, p.w, p.h);

        let tc = crate::theme::colors();
        let corner = crate::theme::button_corner().min(h.saturating_sub(2) / 2);
        let hover = self.motion.hover.value(b.hovered);
        let press = self.motion.press.value(self.pressed);
        let palette = super::chrome::button_palette(b.color, hover, press, b.disabled);
        // Compress the face only. Layout, caption width and hit area stay stable.
        let inset = ((crate::theme::scale(1) * press + 127) / 255).min(w / 4).min(h / 4);
        super::chrome::draw_interactive(
            surface,
            x + inset as i32,
            y + inset as i32,
            w - 2 * inset,
            h - inset,
            corner,
            palette,
            b.focused && !b.disabled,
        );
        let dy = (crate::theme::scale(1) * press + 127) / 255;
        let ink = if b.color == 0 {
            tc.text
        } else {
            super::chrome::contrast_text(b.color)
        };
        super::chrome::draw_caption(
            surface,
            &self.text_base,
            x,
            y + dy as i32,
            w,
            h.saturating_sub(dy),
            true,
            ink,
        );
    }

    fn is_interactive(&self) -> bool {
        !self.text_base.base.disabled
    }

    fn handle_mouse_down(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        self.motion.press.snap(true);
        self.pressed = true;
        EventResponse::CONSUMED
    }

    fn handle_mouse_up(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        self.pressed = false;
        EventResponse::CONSUMED
    }

    fn handle_click(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        EventResponse::CLICK
    }

    fn handle_key_down(&mut self, keycode: u32, _char_code: u32, _modifiers: u32) -> EventResponse {
        if keycode == crate::control::KEY_SPACE || keycode == crate::control::KEY_ENTER {
            self.motion.press.snap(true);
            self.text_base.base.mark_dirty();
            EventResponse::CLICK
        } else {
            EventResponse::IGNORED
        }
    }
}
