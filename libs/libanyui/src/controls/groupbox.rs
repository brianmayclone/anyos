use crate::control::{prepare_render, Control, ControlBase, ControlKind, TextControlBase};

pub struct GroupBox {
    pub(crate) text_base: TextControlBase,
}

impl GroupBox {
    pub fn new(mut text_base: TextControlBase) -> Self {
        text_base.base.padding = crate::control::Padding::all(10);
        Self { text_base }
    }

    pub(crate) fn title_height(&self) -> u32 {
        if self.text_base.text.is_empty() {
            0
        } else {
            (self.text_base.text_style.font_size as u32 + 10).max(24)
        }
    }
}

impl Control for GroupBox {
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
        ControlKind::GroupBox
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;
        let ctx = prepare_render(b, ax, ay);
        let (x, y, w, h) = (ctx.x, ctx.y, ctx.w, ctx.h);
        let tc = crate::theme::colors();
        let corner = crate::theme::card_corner();
        crate::controls::chrome::draw_surface(
            surface,
            x,
            y,
            w,
            h,
            corner,
            crate::controls::chrome::card_palette(ctx.hovered),
        );

        // Keep the title inside the continuous panel. Painting a window-colored
        // patch over the border produces a visible rectangle on nested cards.
        if !self.text_base.text.is_empty() {
            let style = &self.text_base.text_style;
            let fs = crate::draw::scale_font(style.font_size);
            let inset = crate::theme::scale(12);
            let title_h = crate::theme::scale(self.title_height()).min(h);
            let tx = x + inset as i32;
            let color = if ctx.disabled {
                tc.text_disabled
            } else if style.text_color != 0 {
                style.text_color
            } else {
                tc.text_secondary
            };
            crate::draw::draw_text_ex(
                &surface.with_clip(tx, y, w.saturating_sub(2 * inset), title_h),
                tx,
                crate::draw::caption_y(y, title_h, style.font_id, fs),
                color,
                &self.text_base.text,
                style.font_id,
                fs,
            );
        }
    }
}
