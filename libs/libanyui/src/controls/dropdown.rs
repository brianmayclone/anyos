//! DropDown — combobox-style control with a pop-up item list.
//!
//! Items are stored as a pipe-separated string (e.g. "Option A|Option B|Option C").
//! `base.state` holds the selected index.  When clicked, the event loop opens a
//! popup compositor window (reusing the ContextMenu popup infrastructure) to show
//! the item list on top of everything.

use crate::control::{
    prepare_render, Control, ControlBase, ControlKind, EventResponse, TextControlBase,
};
use crate::control::{KEY_DOWN, KEY_ENTER, KEY_ESCAPE, KEY_SPACE, KEY_UP};

pub struct DropDown {
    pub(crate) text_base: TextControlBase,
    hover: crate::motion::Tween,
    /// Set to true when the user clicks the header; the event loop reads
    /// this flag to open a popup and immediately clears it.
    pub(crate) open: bool,
}

impl DropDown {
    pub fn new(text_base: TextControlBase) -> Self {
        Self {
            text_base,
            open: false,
            hover: Default::default(),
        }
    }

    pub fn item_count(&self) -> usize {
        if self.text_base.text.is_empty() {
            return 0;
        }
        self.text_base.text.iter().filter(|&&b| b == b'|').count() + 1
    }

    pub fn item_label(&self, index: usize) -> &[u8] {
        let text = &self.text_base.text;
        let mut seg = 0;
        let mut start = 0;
        for i in 0..text.len() {
            if text[i] == b'|' {
                if seg == index {
                    return &text[start..i];
                }
                seg += 1;
                start = i + 1;
            }
        }
        if seg == index {
            &text[start..]
        } else {
            &[]
        }
    }
}

impl Control for DropDown {
    fn base(&self) -> &ControlBase {
        &self.text_base.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.text_base.base
    }
    fn text_base(&self) -> Option<&TextControlBase> {
        Some(&self.text_base)
    }
    fn text_base_mut(&mut self) -> Option<&mut TextControlBase> {
        Some(&mut self.text_base)
    }
    fn kind(&self) -> ControlKind {
        ControlKind::DropDown
    }

    fn advance_motion(&mut self, now: u32) -> crate::motion::Step {
        let b = &self.text_base.base;
        self.hover.advance(now, b.hovered && !b.disabled, if b.disabled { 0 } else { 96 })
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        let b = &self.text_base.base;
        // A transparent list is drawn by its parent and only opens the popup.
        if b.color_set && b.color >> 24 == 0 {
            return;
        }
        let ctx = prepare_render(b, ax, ay);
        let (x, y, w, h) = (ctx.x, ctx.y, ctx.w, ctx.h);
        let tc = crate::theme::colors();
        let corner = crate::theme::input_corner();

        use crate::controls::chrome::{blend, flat_field_palette};
        let ring = ctx.focused && !ctx.disabled && crate::control::focus_by_keys();
        let mut palette = flat_field_palette(0, false, ring, ctx.disabled);
        let hover = self.hover.value(ctx.hovered);
        if hover != 0 {
            let over = flat_field_palette(0, true, ring, ctx.disabled);
            palette.fill = blend(palette.fill, over.fill, hover);
            palette.border = blend(palette.border, over.border, hover);
        }
        let flat = b.style.flat;
        if ring {
            crate::controls::chrome::draw_focus(surface, x, y, w, h, corner, palette);
        }
        if !flat {
            crate::controls::chrome::draw_surface(surface, x, y, w, h, corner, palette);
        } else if ring || hover != 0 {
            crate::draw::fill_rounded_rect(surface, x, y, w, h, corner, blend(tc.card_bg, tc.control_bg, hover));
        }

        // ── Selected item text ──────────────────────────────────────
        let selected = b.state as usize;
        let label = self.item_label(selected);
        let logical_fs = if self.text_base.text_style.font_size > 0 {
            self.text_base.text_style.font_size
        } else {
            13
        };
        let font_size = crate::draw::scale_font(logical_fs);
        let text_color = if ctx.disabled {
            tc.text_disabled
        } else if flat {
            tc.text_secondary
        } else {
            tc.text
        };
        if !label.is_empty() {
            let content = surface.with_clip(
                x + crate::theme::scale_i32(10),
                y,
                w.saturating_sub(crate::theme::scale(35)),
                h,
            );
            let ty = crate::draw::caption_y(y, h, 0, font_size);
            let label = core::str::from_utf8(label).unwrap_or("");
            let label = crate::dialogs::layout::shorten(
                label,
                w.saturating_sub(crate::theme::scale(35)),
                |s| crate::draw::measure_text_ex(s.as_bytes(), 0, font_size).0,
            );
            crate::draw::draw_text_sized(
                &content,
                x + crate::theme::scale_i32(10),
                ty,
                text_color,
                label.as_bytes(),
                font_size,
            );
        }

        super::chrome::draw_symbol(
            &surface.with_clip(x, y, w, h),
            x + w as i32 - crate::theme::scale_i32(15),
            y + h as i32 / 2,
            super::chrome::Symbol::Down,
            if ctx.disabled {
                tc.text_disabled
            } else {
                tc.text_secondary
            },
        );
    }

    fn is_interactive(&self) -> bool {
        !self.text_base.base.disabled
    }

    fn handle_click(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        // Toggle the popup request flag; the event loop will open
        // a popup compositor window when it sees open == true.
        self.open = !self.open;
        self.text_base.base.mark_dirty();
        EventResponse::CONSUMED
    }

    fn handle_key_down(&mut self, keycode: u32, _char_code: u32, _modifiers: u32) -> EventResponse {
        let n = self.item_count();
        if n == 0 {
            return EventResponse::IGNORED;
        }

        match keycode {
            KEY_DOWN => {
                let cur = self.text_base.base.state;
                if (cur as usize) < n - 1 {
                    self.text_base.base.state = cur + 1;
                    self.text_base.base.mark_dirty();
                    EventResponse::CHANGED
                } else {
                    EventResponse::CONSUMED
                }
            }
            KEY_UP => {
                let cur = self.text_base.base.state;
                if cur > 0 {
                    self.text_base.base.state = cur - 1;
                    self.text_base.base.mark_dirty();
                    EventResponse::CHANGED
                } else {
                    EventResponse::CONSUMED
                }
            }
            KEY_ENTER | KEY_SPACE => {
                // Open the popup
                self.open = true;
                self.text_base.base.mark_dirty();
                EventResponse::CONSUMED
            }
            KEY_ESCAPE => EventResponse::IGNORED,
            _ => EventResponse::IGNORED,
        }
    }

    fn handle_blur(&mut self) {
        self.text_base.base.focused = false;
        self.base_mut().mark_dirty();
    }
}
