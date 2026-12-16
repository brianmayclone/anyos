use crate::control::{
    prepare_render, Control, ControlBase, ControlKind, EventResponse, TextControlBase,
};

pub struct Tag {
    pub(crate) text_base: TextControlBase,
}

impl Tag {
    pub fn new(text_base: TextControlBase) -> Self {
        Self { text_base }
    }
}

impl Control for Tag {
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
        ControlKind::Tag
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;
        let ctx = prepare_render(b, ax, ay);
        let bg = if b.color != 0 {
            b.color
        } else {
            crate::theme::colors().accent
        };
        crate::controls::chrome::draw_surface(
            surface,
            ctx.x,
            ctx.y,
            ctx.w,
            ctx.h,
            ctx.h / 2,
            crate::controls::chrome::accent_palette(bg, ctx.hovered, false, ctx.disabled),
        );
        super::chrome::draw_caption(
            surface,
            &self.text_base,
            ctx.x,
            ctx.y,
            ctx.w,
            ctx.h,
            true,
            super::chrome::contrast_text(bg),
        );
    }

    fn is_interactive(&self) -> bool {
        true
    }

    fn handle_click(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        EventResponse::CLICK
    }
}
