//! SuggestionList: the card with suggestions below a field. It never takes the
//! keyboard. The field keeps it, and the app moves the choice with `state`.
//!
//! The first line of the text is what was typed. Each further line is a row:
//! name of a symbol, text and a quiet remark, separated by 0x1F. Words that
//! were typed are bold in the text. The height follows the rows. `base.state`
//! is the chosen row, `NONE` without one. A click on a row reports a click.

use crate::control::{prepare_render, Control, ControlBase, ControlKind, EventResponse, TextControlBase};
use crate::theme::{scale, scale_i32};
use alloc::vec::Vec;

pub const NONE: u32 = u32::MAX;
const ROW: i32 = 30;
const PAD: i32 = 5;
/// Room for the shadow beside and below the card.
const MARGIN: i32 = 14;
const ICON: u32 = 16;
const TEXT_LEFT: i32 = 36;
const TEXT_SIZE: u16 = 13;
const BOLD: u16 = 1;

struct Row {
    icon: alloc::string::String,
    text: alloc::string::String,
    remark: alloc::string::String,
}

pub struct SuggestionList {
    text_base: TextControlBase,
    typed: alloc::string::String,
    rows: Vec<Row>,
}

/// The parts of `text` that begin with a typed word, in order.
pub fn found(text: &str, typed: &str) -> Vec<core::ops::Range<usize>> {
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let starts: Vec<usize> = text.char_indices().enumerate()
        .filter(|&(i, _)| i == 0 || text.chars().nth(i - 1).is_some_and(|before| !before.is_alphanumeric()))
        .map(|(_, (at, _))| at).collect();
    let mut parts: Vec<core::ops::Range<usize>> = Vec::new();
    for word in typed.split_whitespace() {
        for &start in &starts {
            let mut rest = text[start..].chars();
            let mut end = start;
            if word.chars().all(|c| rest.next().is_some_and(|other| { end += other.len_utf8(); same(c, other) })) {
                parts.push(start..end);
            }
        }
    }
    parts.sort_by_key(|part| (part.start, part.end));
    let mut joined: Vec<core::ops::Range<usize>> = Vec::new();
    for part in parts {
        match joined.last_mut() {
            Some(last) if part.start <= last.end => last.end = last.end.max(part.end),
            _ => joined.push(part),
        }
    }
    joined
}

impl SuggestionList {
    pub fn new(text_base: TextControlBase) -> Self {
        let mut list = Self { text_base, typed: Default::default(), rows: Vec::new() };
        list.text_base.base.state = NONE;
        list
    }

    fn row_at(&self, x: i32, y: i32) -> u32 {
        let inside = x >= MARGIN && x < self.text_base.base.w as i32 - MARGIN;
        match (y - PAD).div_euclid(ROW) {
            row if inside && row >= 0 && (row as usize) < self.rows.len() => row as u32,
            _ => NONE,
        }
    }

    fn choose(&mut self, row: u32) {
        if self.text_base.base.state != row {
            self.text_base.base.state = row;
            self.text_base.base.mark_dirty();
        }
    }

    fn draw_row(&self, surface: &crate::draw::Surface, (x, y, w): (i32, i32, u32), row: &Row, chosen: bool) {
        let tc = crate::theme::colors();
        let h = scale(ROW as u32);
        if chosen {
            crate::draw::fill_rounded_rect(surface, x + scale_i32(PAD), y, w - scale(2 * PAD as u32), h, scale(6), tc.accent);
        }
        let color = if chosen { super::chrome::contrast_text(tc.accent) } else { tc.text };
        let quiet = if chosen { color } else { tc.text_secondary };
        let side = scale(ICON);
        if let Some(pixels) = super::icon_button::symbol_pixels(&row.icon, false, side, quiet) {
            super::icon_button::blit_alpha_opacity(surface, x + scale_i32(12), y + (h - side) as i32 / 2, side, side, &pixels, 255);
        }
        let size = crate::draw::scale_font(TEXT_SIZE);
        let width = |s: &str, font| crate::draw::measure_text_ex(s.as_bytes(), font, size).0;
        let line = crate::draw::caption_y(y, h, 0, size);
        let space = w.saturating_sub(scale((TEXT_LEFT + 12) as u32));
        // A long remark leaves most of the row to the text.
        let for_text = if row.remark.is_empty() { space } else { space * 2 / 3 };
        let text = crate::dialogs::layout::shorten(&row.text, for_text, |s| width(s, BOLD));
        let mut left = x + scale_i32(TEXT_LEFT);
        let mut at = 0;
        let mut put = |part: &str, font| {
            crate::draw::draw_text_ex(surface, left, line, color, part.as_bytes(), font, size);
            left += width(part, font) as i32;
        };
        for part in found(&text, &self.typed) {
            put(&text[at..part.start], 0);
            at = part.end;
            put(&text[part], BOLD);
        }
        put(&text[at..], 0);
        let used = left - x + scale_i32(10);
        let rest = (w as i32 - used - scale_i32(12)).max(0) as u32;
        if !row.remark.is_empty() && rest > scale(24) {
            let remark = crate::dialogs::layout::shorten(&row.remark, rest, |s| width(s, 0));
            crate::draw::draw_text_sized(surface, x + used, line, quiet, remark.as_bytes(), size);
        }
    }
}

impl Control for SuggestionList {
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
        ControlKind::SuggestionList
    }
    fn is_interactive(&self) -> bool {
        true
    }
    fn accepts_focus(&self) -> bool {
        false
    }

    fn set_text(&mut self, text: &[u8]) {
        self.text_base.text = text.to_vec();
        let text = alloc::string::String::from_utf8_lossy(text);
        let mut lines = text.split('\n');
        self.typed = lines.next().unwrap_or_default().into();
        self.rows = lines.filter(|line| !line.is_empty()).map(|line| {
            let mut parts = line.splitn(3, '\u{1f}').map(Into::into);
            let mut next = || parts.next().unwrap_or_default();
            Row { icon: next(), text: next(), remark: next() }
        }).collect();
        self.text_base.base.state = NONE;
        let h = (2 * PAD + ROW * self.rows.len() as i32 + MARGIN) as u32;
        // Before anything else marks it, for what a taller list covered.
        self.set_size(self.text_base.base.w, h);
        self.text_base.base.mark_dirty();
    }

    fn render(&self, surface: &crate::draw::Surface, ax: i32, ay: i32) {
        if self.rows.is_empty() {
            return;
        }
        let ctx = prepare_render(&self.text_base.base, ax, ay);
        let tc = crate::theme::colors();
        let clip = surface.with_clip(ctx.x, ctx.y, ctx.w, ctx.h);
        let margin = scale_i32(MARGIN);
        let (x, y) = (ctx.x + margin, ctx.y);
        let (w, h) = (ctx.w.saturating_sub(2 * margin as u32), ctx.h.saturating_sub(margin as u32));
        if w < scale(80) {
            return;
        }
        let corner = scale(10);
        crate::draw::draw_shadow_rounded_rect(&clip, x, y, w, h, corner as i32, 0, scale_i32(3), scale_i32(10), 80);
        crate::draw::fill_rounded_rect(&clip, x, y, w, h, corner, tc.card_bg);
        crate::draw::draw_rounded_border(&clip, x, y, w, h, corner, tc.card_border);
        for (i, row) in self.rows.iter().enumerate() {
            let top = y + scale_i32(PAD + ROW * i as i32);
            self.draw_row(&clip, (x, top, w), row, self.text_base.base.state == i as u32);
        }
    }

    fn handle_mouse_move(&mut self, x: i32, y: i32) -> EventResponse {
        self.choose(self.row_at(x, y));
        EventResponse::CONSUMED
    }

    fn handle_mouse_leave(&mut self) {
        self.base_mut().hovered = false;
        self.choose(NONE);
    }

    fn handle_mouse_down(&mut self, x: i32, y: i32, _button: u32) -> EventResponse {
        self.choose(self.row_at(x, y));
        EventResponse::CONSUMED
    }

    fn handle_click(&mut self, x: i32, y: i32, button: u32) -> EventResponse {
        self.choose(self.row_at(x, y));
        if button == 1 && self.text_base.base.state != NONE { EventResponse::CLICK } else { EventResponse::CONSUMED }
    }
}
