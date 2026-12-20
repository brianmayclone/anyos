use crate::control::{
    prepare_render, Control, ControlBase, ControlKind, EventResponse, TextControlBase,
};

pub struct Toggle {
    pub(crate) text_base: TextControlBase,
    interaction: crate::motion::Interaction,
    pressed: bool,
    motion: crate::motion::Tween,
}

impl Toggle {
    pub fn new(text_base: TextControlBase) -> Self {
        Self {
            text_base,
            interaction: Default::default(),
            pressed: false,
            motion: Default::default(),
        }
    }
}

impl Control for Toggle {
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
        ControlKind::Toggle
    }

    fn advance_motion(&mut self, now: u32) -> crate::motion::Step {
        let b = &self.text_base.base;
        self.motion
            .advance(now, b.state != 0, if b.disabled { 0 } else { 152 })
            .merge(self.interaction.advance(now, b.hovered, self.pressed, b.disabled))
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;
        let ctx = prepare_render(b, ax, ay);
        let amount = self.motion.value(b.state != 0);
        let tc = crate::theme::colors();
        // Theme dimensions are already physical pixels.
        let tw = crate::theme::toggle_width().min(ctx.w);
        let th = crate::theme::toggle_height().min(ctx.h).min(tw);
        if th < 4 {
            return;
        }
        let x = ctx.x + ((ctx.w - tw) / 2) as i32;
        let y = ctx.y + ((ctx.h - th) / 2) as i32;
        let color = super::chrome::blend(tc.toggle_off, tc.toggle_on, amount);
        let hover = self.interaction.hover.value(ctx.hovered);
        let press = self.interaction.press.value(self.pressed);
        let track = super::chrome::button_palette(color, hover, press, ctx.disabled);
        super::chrome::draw_interactive(
            surface,
            x,
            y,
            tw,
            th,
            th / 2,
            track,
            ctx.focused && !ctx.disabled,
        );

        let thumb = crate::theme::toggle_thumb_size().min(th - 2);
        let inset = (th - thumb) / 2;
        // Stretch toward the other stop while held, keeping the outer edge fixed.
        let extra = ((thumb / 6) * press + 127) / 255;
        let width = thumb + extra.min(tw - th);
        let slide = ((tw - th - (width - thumb)) * amount + 127) / 255;
        let tx = x + (inset + slide) as i32;
        let ty = y + inset as i32;
        let fill = if ctx.disabled {
            super::chrome::blend(tc.toggle_thumb, track.fill, 90)
        } else {
            tc.toggle_thumb
        };
        crate::draw::fill_rounded_rect(
            surface,
            tx,
            ty + crate::theme::scale_i32(1).min(inset as i32),
            width,
            thumb,
            thumb / 2,
            0x32000000,
        );
        crate::draw::fill_rounded_rect(surface, tx, ty, width, thumb, thumb / 2, fill);
    }

    fn is_interactive(&self) -> bool {
        !self.text_base.base.disabled
    }

    fn handle_mouse_down(&mut self, _: i32, _: i32, _: u32) -> EventResponse {
        self.pressed = true;
        self.interaction.press.snap(true);
        EventResponse::CONSUMED
    }

    fn handle_mouse_up(&mut self, _: i32, _: i32, _: u32) -> EventResponse {
        self.pressed = false;
        EventResponse::CONSUMED
    }

    fn handle_click(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        self.text_base.base.state = if self.text_base.base.state != 0 { 0 } else { 1 };
        EventResponse::CHANGED
    }

    fn handle_key_down(&mut self, keycode: u32, _char_code: u32, _modifiers: u32) -> EventResponse {
        if keycode == crate::control::KEY_SPACE || keycode == crate::control::KEY_ENTER {
            self.text_base.base.state = if self.text_base.base.state != 0 { 0 } else { 1 };
            EventResponse::CHANGED
        } else {
            EventResponse::IGNORED
        }
    }
}
