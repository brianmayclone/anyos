use crate::control::{Control, ControlBase, ControlKind, EVENT_CLICK};

pub struct View {
    pub(crate) base: ControlBase,
}

impl View {
    pub fn new(base: ControlBase) -> Self {
        Self { base }
    }
}

impl Control for View {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn kind(&self) -> ControlKind {
        ControlKind::View
    }

    fn handle_key_down(&mut self, key: u32, _char: u32, _modifiers: u32) -> crate::control::EventResponse {
        crate::control::row_key(self, key)
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        if self.base.color != 0 {
            let b = self.base();
            let p = crate::draw::scale_bounds(ax, ay, b.x, b.y, b.w, b.h);
            let inset = crate::theme::scale(b.style.shadow_inset).min(p.w.min(p.h) / 2);
            let radius = crate::theme::scale(b.style.radius).min(p.w.min(p.h) / 2 - inset);
            if inset != 0 {
                let (x, y) = (p.x + inset as i32, p.y + inset as i32);
                let (w, h) = (p.w - 2 * inset, p.h - 2 * inset);
                if w > 0 && h > 0 {
                    crate::draw::draw_shadow_rounded_rect(surface, x, y, w, h, radius as i32,
                        0, inset as i32 / 4, inset as i32 * 3 / 4, 80);
                    crate::draw::fill_rounded_rect(surface, x, y, w, h, radius, b.color);
                }
            } else if radius == 0 {
                crate::draw::fill_rect(surface, p.x, p.y, p.w, p.h, b.color);
            } else {
                crate::draw::fill_rounded_rect(surface, p.x, p.y, p.w, p.h, radius, b.color);
            }
        }
        // Only as a button. Programs also give the keys to a view that shows for itself where they go.
        if self.base.focused && crate::control::focus_by_keys() && self.get_event_callback(EVENT_CLICK).is_some() {
            let b = self.base();
            let p = crate::draw::scale_bounds(ax, ay, b.x, b.y, b.w, b.h);
            let radius = crate::theme::scale(b.style.radius.max(6)).min(p.w.min(p.h) / 2);
            crate::draw::draw_rounded_border(surface, p.x, p.y, p.w, p.h, radius, crate::theme::colors().accent);
        }
        if self.base.drop_hover {
            draw_drop_hover_border(surface, ax, ay, self.base());
        }
    }
}

/// Draws a 2-pixel accent border around the control's bounds to indicate
/// it is the active drop target during a drag. Placed here (rather than on
/// `ControlBase`) so every container that wants to opt in can call it from
/// its own `render` override without paying the cost when no drag is active.
pub fn draw_drop_hover_border(surface: &crate::draw::Surface, ax: i32, ay: i32, b: &ControlBase) {
    const BORDER: u32 = 0xFF2E8BFF; // accent blue, fully opaque
    const THICKNESS: u32 = 2;
    let p = crate::draw::scale_bounds(ax, ay, b.x, b.y, b.w, b.h);
    // Top + bottom edges.
    crate::draw::fill_rect(surface, p.x, p.y, p.w, THICKNESS, BORDER);
    if p.h > THICKNESS {
        crate::draw::fill_rect(
            surface,
            p.x,
            p.y + p.h as i32 - THICKNESS as i32,
            p.w,
            THICKNESS,
            BORDER,
        );
    }
    // Left + right edges.
    crate::draw::fill_rect(surface, p.x, p.y, THICKNESS, p.h, BORDER);
    if p.w > THICKNESS {
        crate::draw::fill_rect(
            surface,
            p.x + p.w as i32 - THICKNESS as i32,
            p.y,
            THICKNESS,
            p.h,
            BORDER,
        );
    }
}
