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
        let style = self.text_base.text_style;
        let fs = crate::draw::scale_font(style.font_size);
        let side = super::mark::side(fs).min(ctx.h).min(ctx.w);
        let y = ctx.y + (ctx.h - side) as i32 / 2;
        if b.state == 0 {
            // Nothing to report.
            let dot = side / 2;
            let inset = ((side - dot) / 2) as i32;
            crate::draw::fill_rounded_rect(surface, ctx.x + inset, y + inset, dot, dot, dot / 2, tc.text_disabled);
        } else {
            let mark = b.state.min(super::mark::INFO);
            super::mark::draw(surface, mark, ctx.x, y, side, super::mark::color(mark));
        }
        if !self.text_base.text.is_empty() {
            crate::draw::draw_text_ex(
                surface,
                ctx.x + super::mark::advance(super::mark::INFO, fs) as i32,
                crate::draw::caption_y(ctx.y, ctx.h, style.font_id, fs),
                if style.text_color != 0 { style.text_color } else { tc.text },
                &self.text_base.text,
                style.font_id,
                fs,
            );
        }
    }
}
