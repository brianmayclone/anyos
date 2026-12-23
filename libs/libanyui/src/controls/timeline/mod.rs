//! Rows of bars along a common time axis: what threads, processors or devices
//! did and when. The wheel with Ctrl zooms, dragging a part shows it alone,
//! dragging the axis moves, and a double click shows everything again.
use crate::control::{prepare_render, Control, ControlBase, ControlKind, EventResponse};
use crate::draw;
use alloc::vec::Vec;

#[path = "../scroll_metrics.rs"]
#[allow(dead_code)]
mod scroll_metrics;
mod view;
use view::View;

pub const NONE: u32 = u32::MAX;
const AXIS: u32 = 22;
const ROW: u32 = 24;
/// Between a bar and the edges of its row.
const GAP: u32 = 3;
const FONT: u16 = 11;

/// Shared with `libanyui_client::TimelineItem`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Item {
    /// Microseconds.
    pub start: u64,
    pub end: u64,
    pub row: u32,
    /// ARGB, 0 for the accent colour.
    pub color: u32,
    /// Per cent of the row.
    pub height: u32,
    /// Index of a name, or `NONE`.
    pub name: u32,
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    No,
    /// Position at which the button went down, and the current one.
    Part(i32, i32),
    Axis(i32),
}

pub struct Timeline {
    base: ControlBase,
    /// By row and start. The second value is the index that the program knows.
    items: Vec<(Item, u32)>,
    /// First item of each row, and the end.
    first: Vec<usize>,
    /// The longest item of each row, to find what reaches into the view.
    longest: Vec<u64>,
    rows: Vec<Vec<u8>>,
    names: Vec<Vec<u8>>,
    head: u32,
    pub view: Viewed,
    scroll: i32,
    drag: Drag,
    hovered: u32,
    pointer: i32,
    /// The button went down and up at the same place.
    clicked: bool,
}

/// Length, first and last shown moment.
pub type Viewed = (u64, u64, u64);

fn lines(text: &[u8]) -> Vec<Vec<u8>> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split(|b| *b == b'\n').map(|l| l.to_vec()).collect()
}

impl Timeline {
    pub fn new(base: ControlBase) -> Self {
        let mut this = Self {
            base,
            items: Vec::new(),
            first: Vec::new(),
            longest: Vec::new(),
            rows: Vec::new(),
            names: Vec::new(),
            head: 120,
            view: (1, 0, 1),
            scroll: 0,
            drag: Drag::No,
            hovered: NONE,
            pointer: 0,
            clicked: false,
        };
        this.base.state = NONE;
        this
    }

    /// `rows` and `names` are separated by line feeds. Shows everything.
    pub fn set_data(&mut self, items: &[Item], rows: &[u8], names: &[u8], length: u64) {
        self.rows = lines(rows);
        self.names = lines(names);
        let count = self.rows.len() as u32;
        self.items = items.iter().zip(0..).filter(|(i, _)| i.row < count && i.end >= i.start).map(|(i, n)| (*i, n)).collect();
        self.items.sort_by_key(|(i, n)| (i.row, i.start, *n));
        self.first = (0..=count).map(|row| self.items.partition_point(|(i, _)| i.row < row)).collect();
        self.longest = (0..count as usize)
            .map(|row| self.items[self.first[row]..self.first[row + 1]].iter().map(|(i, _)| i.end - i.start).max().unwrap_or(0))
            .collect();
        self.keep(View::new(length));
        self.scroll = 0;
        self.drag = Drag::No;
        self.hovered = NONE;
        self.base.state = NONE;
        self.base.mark_dirty();
    }

    /// Logical width of the names of the rows.
    pub fn set_head(&mut self, width: u32) {
        self.head = width;
        self.base.mark_dirty();
    }

    pub fn show(&mut self, from: u64, to: u64) {
        let mut view = self.shown();
        view.show(from, to);
        self.keep(view);
    }

    /// The item under the pointer.
    pub fn hovered(&self) -> u32 {
        self.hovered
    }

    fn shown(&self) -> View {
        View { length: self.view.0, from: self.view.1, to: self.view.2 }
    }

    /// True if something else is shown now.
    fn keep(&mut self, view: View) -> bool {
        let new = (view.length, view.from, view.to);
        let changed = self.view != new;
        self.view = new;
        if changed {
            self.base.mark_dirty();
        }
        changed
    }

    fn changed(&mut self, view: View) -> EventResponse {
        if self.keep(view) { EventResponse::CHANGED } else { EventResponse::CONSUMED }
    }

    fn width(&self) -> u32 {
        self.base.w.saturating_sub(self.head).max(1)
    }

    fn deepest(&self) -> i32 {
        (self.rows.len() as i32 * ROW as i32 - self.base.h.saturating_sub(AXIS) as i32).max(0)
    }

    fn scroll_to(&mut self, to: i32) -> bool {
        let to = to.clamp(0, self.deepest());
        let changed = to != self.scroll;
        self.scroll = to;
        changed
    }

    /// Items of a row that may be visible.
    fn near(&self, row: usize, from: u64, to: u64) -> &[(Item, u32)] {
        let all = &self.items[self.first[row]..self.first[row + 1]];
        let earliest = from.saturating_sub(self.longest[row]);
        let a = all.partition_point(|(i, _)| i.start < earliest);
        let b = all.partition_point(|(i, _)| i.start <= to);
        &all[a..b.max(a)]
    }

    /// The shortest item at this place, since others may lie below it.
    fn hit(&self, lx: i32, ly: i32) -> u32 {
        let y = ly - AXIS as i32;
        if y < 0 || lx < self.head as i32 {
            return NONE;
        }
        let row = (y + self.scroll) as usize / ROW as usize;
        if row >= self.rows.len() {
            return NONE;
        }
        let (view, width) = (self.shown(), self.width());
        let x = lx - self.head as i32;
        // Short items are drawn wider than they are.
        let (from, to) = (view.time(x - 2, width), view.time(x + 2, width));
        let near = self.near(row, from, to).iter().filter(|(i, _)| i.end >= from);
        near.min_by_key(|(i, _)| i.end - i.start).map_or(NONE, |(_, n)| *n)
    }
}

impl Control for Timeline {
    fn base(&self) -> &ControlBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut ControlBase {
        &mut self.base
    }
    fn kind(&self) -> ControlKind {
        ControlKind::Timeline
    }

    fn render(&self, surface: &draw::Surface, ax: i32, ay: i32) {
        use crate::theme::{scale, scale_i32};
        let ctx = prepare_render(&self.base, ax, ay);
        let tc = crate::theme::colors();
        let back = if self.base.color_set { self.base.color } else { tc.editor_bg };
        draw::fill_rect(surface, ctx.x, ctx.y, ctx.w, ctx.h, back);
        let (head, axis, row_height) = (scale(self.head), scale(AXIS), scale(ROW));
        if ctx.w <= head || ctx.h <= axis {
            return;
        }
        let (left, width) = (ctx.x + head as i32, ctx.w - head);
        let font = draw::scale_font(FONT);
        let view = self.shown();

        let body = surface.with_clip(ctx.x, ctx.y + axis as i32, ctx.w, ctx.h - axis);
        let bars = surface.with_clip(left, ctx.y + axis as i32, width, ctx.h - axis);
        let labels = surface.with_clip(ctx.x, ctx.y + axis as i32, head.saturating_sub(scale(6)), ctx.h - axis);
        let top = |row: usize| ctx.y + axis as i32 + scale_i32(row as i32 * ROW as i32 - self.scroll);
        let seen = (self.scroll as usize / ROW as usize)..self.rows.len();
        let seen = || seen.clone().take_while(|&row| top(row) < ctx.y + ctx.h as i32);
        for row in seen().filter(|row| row % 2 == 1) {
            draw::fill_rect(&body, ctx.x, top(row), ctx.w, row_height, tc.alt_row_bg);
        }

        // The axis, and its marks through all rows.
        let step = view.step(width, scale(76));
        let marks = surface.with_clip(left, ctx.y, width, ctx.h);
        let mut time = view.from.div_ceil(step) * step;
        while time <= view.to {
            let x = left + view.x(time, width);
            draw::fill_rect(&marks, x, ctx.y + axis as i32 - scale_i32(5), 1, ctx.h, tc.separator);
            let text = view::mark(time, step);
            draw::draw_text_sized(&marks, x + scale_i32(4), ctx.y + scale_i32(3), tc.text_secondary, text.as_bytes(), font);
            let Some(next) = time.checked_add(step) else { break };
            time = next;
        }
        draw::fill_rect(surface, ctx.x, ctx.y + axis as i32 - 1, ctx.w, 1, tc.separator);

        for row in seen() {
            let y = top(row);
            let text = &self.rows[row];
            draw::draw_text_sized(&labels, ctx.x + scale_i32(8), draw::caption_y(y, row_height, 0, font), tc.text, text, font);
            let most = row_height - 2 * scale(GAP);
            // Thousands of short items share a pixel. One of each colour is enough.
            let mut drawn: Option<(i32, u32, u32)> = None;
            for (item, number) in self.near(row, view.from, view.to) {
                if item.end < view.from {
                    continue;
                }
                let a = view.x(item.start, width).max(-1);
                let b = view.x(item.end, width).min(width as i32 + 1).max(a + 1);
                let marked = *number == self.base.state;
                if !marked && drawn.is_some_and(|(to, color, height)| b <= to && color == item.color && height >= item.height) {
                    continue;
                }
                drawn = Some((b, item.color, item.height));
                let color = if item.color == 0 { tc.accent } else { item.color };
                let height = (most * item.height.min(100) / 100).max(scale(2));
                let (x, w) = (left + a, (b - a) as u32);
                let y0 = y + (scale(GAP) + most - height) as i32;
                let round = if w > scale(6) { scale(3).min(height / 2) } else { 0 };
                if round > 0 {
                    draw::fill_rounded_rect(&bars, x, y0, w, height, round, color);
                } else {
                    draw::fill_rect(&bars, x, y0, w, height, color);
                }
                if marked {
                    draw::draw_rounded_border(&bars, x - 1, y0 - 1, w + 2, height + 2, round + 1, tc.text);
                }
                let name = self.names.get(item.name as usize).filter(|_| w > scale(24) && item.height > 60);
                if let Some(name) = name {
                    // Long bars begin outside. Their name stays visible.
                    let (from, room) = (x.max(left) + scale_i32(5), (x + w as i32).min(left + width as i32));
                    let room = (room - from - scale_i32(3)).max(0) as u32;
                    // A few letters of a name only confuse.
                    if room >= scale(60) || draw::text_size_at(name, font).0 <= room {
                        let inside = bars.with_clip(from, y0, room, height);
                        draw::draw_text_sized(&inside, from, draw::caption_y(y0, height, 0, font), readable(color), name, font);
                    }
                }
            }
        }

        if let Drag::Part(a, b) = self.drag {
            let (a, b) = (scale_i32(a.min(b)), scale_i32(a.max(b)));
            draw::fill_rect(&bars, ctx.x + a, ctx.y + axis as i32, (b - a) as u32, ctx.h, tc.accent & 0xFF_FFFF | 0x4000_0000);
        }
        let deepest = self.deepest();
        if deepest > 0 && ctx.hovered {
            let room = ctx.h - axis;
            let all = room + scale(deepest as u32);
            let thumb = (room as u64 * room as u64 / all as u64).max(scale(20) as u64) as u32;
            let at = (room.saturating_sub(thumb) as u64 * self.scroll as u64 / deepest as u64) as i32;
            let w = scale(scroll_metrics::THUMB_W);
            draw::fill_rounded_rect(surface, ctx.x + ctx.w as i32 - w as i32 - scale_i32(3), ctx.y + axis as i32 + at, w, thumb, w / 2, tc.scrollbar);
        }
    }

    fn is_interactive(&self) -> bool {
        !self.base.disabled
    }

    fn accepts_focus(&self) -> bool {
        !self.base.disabled
    }

    fn handle_mouse_down(&mut self, lx: i32, ly: i32, button: u32) -> EventResponse {
        if button & 1 == 0 || lx < self.head as i32 {
            return EventResponse::CONSUMED;
        }
        self.drag = if ly < AXIS as i32 { Drag::Axis(lx) } else { Drag::Part(lx, lx) };
        EventResponse::CONSUMED
    }

    fn handle_mouse_move(&mut self, lx: i32, ly: i32) -> EventResponse {
        self.hovered = self.hit(lx, ly);
        self.pointer = lx;
        match self.drag {
            Drag::No => EventResponse::IGNORED,
            Drag::Part(from, _) => {
                self.drag = Drag::Part(from, lx.clamp(self.head as i32, self.base.w as i32));
                self.base.mark_dirty();
                EventResponse::CONSUMED
            }
            Drag::Axis(from) => {
                let (mut view, width) = (self.shown(), self.width());
                view.pan(from - lx, width);
                self.drag = Drag::Axis(lx);
                self.changed(view)
            }
        }
    }

    fn handle_mouse_up(&mut self, lx: i32, ly: i32, _button: u32) -> EventResponse {
        let drag = core::mem::replace(&mut self.drag, Drag::No);
        self.base.mark_dirty();
        self.clicked = false;
        let Drag::Part(from, to) = drag else {
            return if drag == Drag::No { EventResponse::CONSUMED } else { EventResponse::CHANGED };
        };
        if from.abs_diff(to) < 5 {
            // A click, not a drag.
            self.clicked = true;
            self.base.state = self.hit(lx, ly);
            return EventResponse::CONSUMED;
        }
        let (mut view, width, head) = (self.shown(), self.width(), self.head as i32);
        let (a, b) = (view.time(from.min(to) - head, width), view.time(from.max(to) - head, width));
        view.show(a, b);
        self.changed(view)
    }

    fn handle_mouse_leave(&mut self) {
        self.hovered = NONE;
        self.base.hovered = false;
        self.base.mark_dirty();
    }

    fn handle_double_click(&mut self, _lx: i32, _ly: i32, _button: u32) -> EventResponse {
        // Two parts chosen one after the other are no double click.
        let view = if self.clicked { View::new(self.view.0) } else { self.shown() };
        self.changed(view)
    }

    fn handle_scroll(&mut self, delta: i32) -> EventResponse {
        let modifiers = crate::state().last_modifiers;
        let (mut view, width) = (self.shown(), self.width());
        if modifiers & crate::control::MOD_CTRL != 0 {
            view.zoom(delta, self.pointer - self.head as i32, width);
            return self.changed(view);
        }
        if modifiers & crate::control::MOD_SHIFT != 0 {
            view.pan(-delta * 40, width);
            return self.changed(view);
        }
        if self.scroll_to(self.scroll - delta * ROW as i32) {
            self.base.mark_dirty();
        }
        EventResponse::CONSUMED
    }

    fn handle_key_down(&mut self, keycode: u32, char_code: u32, _modifiers: u32) -> EventResponse {
        use crate::control::{KEY_DOWN, KEY_LEFT, KEY_RIGHT, KEY_UP};
        let (mut view, width) = (self.shown(), self.width());
        match (keycode, char::from_u32(char_code)) {
            (KEY_LEFT, _) => view.pan(-40, width),
            (KEY_RIGHT, _) => view.pan(40, width),
            (KEY_UP | KEY_DOWN, _) => {
                let by = if keycode == KEY_UP { -(ROW as i32) } else { ROW as i32 };
                self.scroll_to(self.scroll + by);
                self.base.mark_dirty();
                return EventResponse::CONSUMED;
            }
            (_, Some('+')) => view.zoom(1, width as i32 / 2, width),
            (_, Some('-')) => view.zoom(-1, width as i32 / 2, width),
            _ => return EventResponse::IGNORED,
        }
        self.changed(view)
    }
}

/// Black or white, whichever stands out.
fn readable(color: u32) -> u32 {
    let part = |shift: u32| color >> shift & 255;
    let light = part(16) * 299 + part(8) * 587 + part(0) * 114;
    if light > 150_000 { 0xFF1E1E1E } else { 0xFFFFFFFF }
}
