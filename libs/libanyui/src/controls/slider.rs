use crate::control::{prepare_render, Control, ControlBase, ControlKind, EventResponse};

const THUMB: u32 = 16;

pub struct Slider {
    pub(crate) base: ControlBase,
    motion: crate::motion::Interaction,
    dragging: bool,
}

impl Slider {
    pub fn new(base: ControlBase) -> Self {
        Self {
            base,
            motion: Default::default(),
            dragging: false,
        }
    }

    /// The thumb stays inside a low slider. What lies outside is not repainted.
    fn thumb(&self) -> u32 {
        THUMB.min(self.base.h).max(4)
    }

    pub(crate) fn value_from_x(&self, local_x: i32) -> u32 {
        // The centre of the thumb travels from one end to the other.
        let thumb = self.thumb() as i32;
        let usable = self.base.w as i32 - thumb;
        if usable <= 0 {
            return 0;
        }
        let along = (local_x - thumb / 2).clamp(0, usable);
        ((along * 100 + usable / 2) / usable) as u32
    }
}

impl Control for Slider {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn kind(&self) -> ControlKind {
        ControlKind::Slider
    }

    fn advance_motion(&mut self, now: u32) -> crate::motion::Step {
        self.motion.advance(now, self.base.hovered || self.dragging, self.dragging, self.base.disabled)
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = self.base();
        let ctx = prepare_render(b, ax, ay);
        let (x, y, w, h) = (ctx.x, ctx.y, ctx.w, ctx.h);
        let tc = crate::theme::colors();
        let track_h = crate::theme::scale(4);
        let track_r = track_h / 2;
        let track_y = y + (h as i32 - track_h as i32) / 2;
        // Round, and as white as the switches, so it stands out in both designs.
        let thumb = crate::theme::scale(self.thumb());
        let (thumb_w, thumb_h, thumb_r) = (thumb, thumb, thumb / 2);
        let val = b.state.min(100);
        let usable = w.saturating_sub(thumb_w);
        let thumb_x = x + (usable as u64 * val as u64 / 100) as i32;
        let thumb_y = y + (h as i32 - thumb_h as i32) / 2;

        let fade = |color| {
            if ctx.disabled {
                crate::controls::chrome::blend(color, tc.window_bg, 128)
            } else {
                color
            }
        };
        // Darker than a light toolbar, which has the colour of a switch that is off.
        let track = crate::controls::chrome::blend(tc.toggle_off, tc.text, 24);
        crate::draw::fill_rounded_rect(surface, x, track_y, w, track_h, track_r, fade(track));
        let fill_w = (thumb_x - x) as u32 + thumb_r;
        crate::draw::fill_rounded_rect(surface, x, track_y, fill_w, track_h, track_r, fade(tc.accent));

        let mut thumb_palette = crate::controls::chrome::button_palette(
            tc.toggle_thumb,
            self.motion.hover.value(ctx.hovered || self.dragging),
            self.motion.press.value(self.dragging),
            ctx.disabled,
        );
        // White on a white card needs a stronger edge than a grey button.
        thumb_palette.border =
            crate::controls::chrome::blend(thumb_palette.fill, 0xFF000000, if ctx.disabled { 40 } else { 72 });

        if ctx.focused && !ctx.disabled {
            crate::controls::chrome::draw_focus(
                surface,
                thumb_x,
                thumb_y,
                thumb_w,
                thumb_h,
                thumb_r,
                thumb_palette,
            );
        }
        crate::controls::chrome::draw_surface(
            surface,
            thumb_x,
            thumb_y,
            thumb_w,
            thumb_h,
            thumb_r,
            thumb_palette,
        );
    }

    fn is_interactive(&self) -> bool {
        !self.base.disabled
    }

    fn handle_mouse_down(&mut self, lx: i32, _ly: i32, _button: u32) -> EventResponse {
        self.dragging = true;
        self.base.state = self.value_from_x(lx);
        EventResponse::CHANGED
    }

    fn handle_mouse_move(&mut self, lx: i32, _ly: i32) -> EventResponse {
        if self.dragging {
            self.base.state = self.value_from_x(lx);
            EventResponse::CHANGED
        } else {
            EventResponse::IGNORED
        }
    }

    fn handle_mouse_up(&mut self, lx: i32, _ly: i32, _button: u32) -> EventResponse {
        if self.dragging {
            self.dragging = false;
            self.base.state = self.value_from_x(lx);
            EventResponse::CHANGED
        } else {
            EventResponse::CONSUMED
        }
    }

    fn handle_key_down(&mut self, keycode: u32, _char_code: u32, _modifiers: u32) -> EventResponse {
        let step = 5u32;
        match keycode {
            crate::control::KEY_LEFT | crate::control::KEY_DOWN => {
                self.base.state = self.base.state.saturating_sub(step);
                EventResponse::CHANGED
            }
            crate::control::KEY_RIGHT | crate::control::KEY_UP => {
                self.base.state = (self.base.state + step).min(100);
                EventResponse::CHANGED
            }
            _ => EventResponse::IGNORED,
        }
    }
}
