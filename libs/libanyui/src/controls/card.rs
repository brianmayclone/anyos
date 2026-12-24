use crate::control::{prepare_render, Control, ControlBase, ControlKind};

pub struct Card {
    pub(crate) base: ControlBase,
}

impl Card {
    pub fn new(base: ControlBase) -> Self {
        Self { base }
    }
}

impl Control for Card {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn kind(&self) -> ControlKind {
        ControlKind::Card
    }

    fn handle_key_down(&mut self, key: u32, _char: u32, _modifiers: u32) -> crate::control::EventResponse {
        crate::control::row_key(self, key)
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = self.base();
        let ctx = prepare_render(b, ax, ay);
        let corner = crate::theme::card_corner();

        crate::controls::chrome::draw_card(
            surface,
            ctx.x,
            ctx.y,
            ctx.w,
            ctx.h,
            corner,
        );
        if b.focused && crate::control::focus_by_keys() {
            crate::draw::draw_rounded_border(surface, ctx.x, ctx.y, ctx.w, ctx.h, corner, crate::theme::colors().accent);
        }
    }
}
