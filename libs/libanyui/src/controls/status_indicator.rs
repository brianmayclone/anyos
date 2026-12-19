use crate::control::{prepare_render, Control, ControlBase, ControlKind, TextControlBase};

pub struct StatusIndicator {
    pub(crate) text_base: TextControlBase,
}

impl StatusIndicator {
    pub fn new(text_base: TextControlBase) -> Self {
        Self { text_base }
    }
}

impl Control for StatusIndicator {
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
        ControlKind::StatusIndicator
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;
        let ctx = prepare_render(b, ax, ay);
        let tc = crate::theme::colors();
        let dot_color = match b.state {
            0 => tc.text_disabled,
            1 => tc.success,
            2 => tc.warning,
            _ => tc.destructive,
        };
        let dot_size = crate::theme::scale(10).min(ctx.h).min(ctx.w);
        let dot_radius = crate::theme::scale(5);
        crate::controls::chrome::draw_surface(
            surface,
            ctx.x,
            ctx.y + ((ctx.h - dot_size) / 2) as i32,
            dot_size,
            dot_size,
            dot_radius,
            crate::controls::chrome::accent_palette(dot_color, false, false, false),
        );
        if !self.text_base.text.is_empty() {
            let fs = crate::draw::scale_font(self.text_base.text_style.font_size);
            let fid = self.text_base.text_style.font_id;
            crate::draw::draw_text_ex(
                surface,
                ctx.x + crate::theme::scale_i32(14),
                crate::draw::caption_y(ctx.y, ctx.h, fid, fs),
                tc.text,
                &self.text_base.text,
                fid,
                fs,
            );
        }
    }
}
