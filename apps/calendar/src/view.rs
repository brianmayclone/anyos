//! Main calendar canvas: day / week / month / agenda rendering and mouse interaction
//! (create by dragging, move, resize top/bottom edge, cross-day dragging).
use crate::data::{now, Data};
use crate::date::*;
use crate::model::*;
use alloc::{format, string::String, vec::Vec};
use libanyui_client as ui;

pub const GUTTER: i32 = 56;
const HEAD_H: i32 = 54;
const HOUR_H: i32 = 52;
const SNAP: i64 = 15;
const STRIP_ROW: i32 = 20;
const MONTH_HEAD: i32 = 34;
const MONTH_LANE: i32 = 19;
const DRAG_THRESHOLD: i32 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Day,
    Week,
    Month,
    Agenda,
}

impl Mode {
    pub fn from_index(i: u32) -> Mode {
        match i {
            0 => Mode::Day,
            1 => Mode::Week,
            2 => Mode::Month,
            _ => Mode::Agenda,
        }
    }
    pub fn index(self) -> u32 {
        self as u32
    }
}

/// What the application must do after a mouse interaction.
pub enum Action {
    None,
    Redraw,
    Edit(Occ),
    /// A recurring instance was dragged: ask whether it affects one or all events.
    RecurMove { occ: Occ, ds: i64, de: i64 },
    Create { start: i64, end: i64, all_day: bool },
    /// Event data was modified by a drag.
    Changed,
    GoDay(i64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Region {
    Grid,
    Strip,
    Month,
    Agenda,
    DayHead,
}

#[derive(Clone, Copy)]
struct Hit {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    occ: Occ,
    region: Region,
    day: i64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Grab {
    Body,
    Top,
    Bottom,
}

#[derive(Clone, Copy)]
enum Drag {
    /// Mouse down on an event; becomes a move/resize once the pointer leaves the threshold.
    Event { hit: Hit, grab: Grab, px: i32, py: i32, abs_grab: i64, active: bool, new_start: i64, new_end: i64, editable: bool },
    Create { region: Region, day0: i64, min0: i64, px: i32, py: i32, day1: i64, min1: i64, active: bool },
    Head { day: i64, px: i32, py: i32 },
}

pub struct View {
    pub mode: Mode,
    pub anchor: i64,
    pub w: i32,
    pub h: i32,
    pub scroll: i32,
    pub filter: String,
    pub de: bool,
    occ: Vec<Occ>,
    hits: Vec<Hit>,
    drag: Option<Drag>,
    /// Identity (event index, occurrence start) of the hovered event.
    hover: Option<(usize, i64)>,
}

// ── Drawing helpers ──────────────────────────────────────────────────────────

pub fn blend(a: u32, b: u32, t: u32) -> u32 {
    let mix = |sh: u32| -> u32 {
        let ca = (a >> sh) & 255;
        let cb = (b >> sh) & 255;
        ((ca * (255 - t) + cb * t) / 255) & 255
    };
    0xFF00_0000 | mix(16) << 16 | mix(8) << 8 | mix(0)
}

pub(super) fn rrect(c: &ui::Canvas, x: i32, y: i32, w: i32, h: i32, r: i32, color: u32) {
    if w <= 0 || h <= 0 {
        return;
    }
    let r = r.min(w / 2).min(h / 2).max(0);
    if r == 0 {
        c.fill_rect(x, y, w as u32, h as u32, color);
        return;
    }
    c.fill_rect(x, y + r, w as u32, (h - 2 * r) as u32, color);
    for i in 0..r {
        // Inset of the corner arc on row `i` (0 = outermost).
        let dy = r - i;
        let mut inset = 0;
        while inset < r && (r - inset) * (r - inset) + dy * dy > r * r {
            inset += 1;
        }
        let rw = (w - 2 * inset).max(0) as u32;
        c.fill_rect(x + inset, y + i, rw, 1, color);
        c.fill_rect(x + inset, y + h - 1 - i, rw, 1, color);
    }
}

pub(super) fn fit(s: &str, max_w: i32, size: u16, font: u16) -> String {
    let s = s.lines().next().unwrap_or("");
    if max_w <= 6 || s.is_empty() {
        return String::new();
    }
    if ui::measure_text(s, font, size).0 as i32 <= max_w {
        return s.into();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let mut cand: String = chars[..mid].iter().collect();
        cand.push_str("...");
        if ui::measure_text(&cand, font, size).0 as i32 <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 {
        return String::new();
    }
    let mut out: String = chars[..lo].iter().collect();
    out.push_str("...");
    out
}

fn text(c: &ui::Canvas, x: i32, y: i32, color: u32, font: u32, size: u16, s: &str) {
    if !s.is_empty() {
        c.draw_text(x, y, color, font, size, s);
    }
}

fn text_centered(c: &ui::Canvas, cx: i32, y: i32, color: u32, font: u32, size: u16, s: &str) {
    let w = ui::measure_text(s, font as u16, size).0 as i32;
    text(c, cx - w / 2, y, color, font, size, s);
}

struct Colors {
    bg: u32,
    text: u32,
    dim: u32,
    line: u32,
    faint: u32,
    accent: u32,
    today_bg: u32,
    other_bg: u32,
}

fn colors() -> Colors {
    let tc = ui::theme::colors();
    let dark = tc.window_bg & 255 < 128;
    Colors {
        bg: tc.window_bg,
        text: tc.text,
        dim: tc.text_secondary,
        line: blend(tc.window_bg, tc.text, if dark { 40 } else { 34 }),
        faint: blend(tc.window_bg, tc.text, if dark { 22 } else { 16 }),
        accent: crate::CORAL,
        today_bg: blend(tc.window_bg, crate::CORAL, 17),
        other_bg: blend(tc.window_bg, tc.text, if dark { 10 } else { 7 }),
    }
}

/// Lane assignment for spans over day columns. Returns (occ index, col0, col1 inclusive, lane).
fn span_layout(occs: &[(usize, i64, i64)], first_day: i64, cols: i64) -> Vec<(usize, i64, i64, usize)> {
    let mut items: Vec<(usize, i64, i64)> = occs
        .iter()
        .map(|&(i, s, e)| (i, (s - first_day).max(0), (e - first_day).min(cols - 1)))
        .collect();
    items.sort_by(|a, b| a.1.cmp(&b.1).then((b.2 - b.1).cmp(&(a.2 - a.1))));
    let mut lane_end: Vec<i64> = Vec::new();
    let mut out = Vec::new();
    for (i, c0, c1) in items {
        let lane = match lane_end.iter().position(|&e| e < c0) {
            Some(l) => l,
            None => {
                lane_end.push(-1);
                lane_end.len() - 1
            }
        };
        lane_end[lane] = c1;
        out.push((i, c0, c1, lane));
    }
    out
}

impl View {
    pub fn new(w: i32, h: i32, de: bool) -> View {
        View {
            mode: Mode::Month,
            anchor: crate::data::today(),
            w,
            h,
            scroll: 8 * HOUR_H - 10,
            filter: String::new(),
            de,
            occ: Vec::new(),
            hits: Vec::new(),
            drag: None,
            hover: None,
        }
    }

    // ── Navigation / range ───────────────────────────────────────────────────

    fn cols(&self) -> i64 {
        if self.mode == Mode::Day { 1 } else { 7 }
    }

    pub fn first_day(&self) -> i64 {
        match self.mode {
            Mode::Day | Mode::Agenda => self.anchor,
            Mode::Week => week_start(self.anchor),
            Mode::Month => {
                let (y, m, _) = civil_from_days(self.anchor);
                week_start(days_from_civil(y, m, 1))
            }
        }
    }

    fn month_rows(&self) -> i64 {
        let (y, m, _) = civil_from_days(self.anchor);
        let first = days_from_civil(y, m, 1);
        (weekday(first) as i64 + days_in_month(y, m) as i64 + 6) / 7
    }

    fn range(&self) -> (i64, i64) {
        let f = self.first_day();
        match self.mode {
            Mode::Day => (f, f + 1),
            Mode::Week => (f, f + 7),
            Mode::Month => (f, f + self.month_rows() * 7),
            Mode::Agenda => (f, f + if self.filter.is_empty() { 60 } else { 730 }),
        }
    }

    pub fn shift(&mut self, dir: i64) {
        self.anchor = match self.mode {
            Mode::Day => self.anchor + dir,
            Mode::Week => self.anchor + 7 * dir,
            Mode::Month => add_months(self.anchor, dir as i32),
            Mode::Agenda => self.anchor + 30 * dir,
        };
        self.scroll = if self.mode == Mode::Agenda { 0 } else { self.scroll };
    }

    pub fn title(&self) -> String {
        let de = self.de;
        let (y, m, d) = civil_from_days(self.anchor);
        match self.mode {
            Mode::Day => format!("{}. {} {}", d, month_name(m, de), y),
            Mode::Month => format!("{} {}", month_name(m, de), y),
            Mode::Agenda => if self.filter.is_empty() { (if de { "Agenda" } else { "Agenda" }).into() } else { format!("\"{}\"", self.filter) },
            Mode::Week => {
                let f = week_start(self.anchor);
                let (y0, m0, d0) = civil_from_days(f);
                let (y1, m1, d1) = civil_from_days(f + 6);
                let short = |m: u32| -> String { month_name(m, de).chars().take(3).collect() };
                if m0 == m1 {
                    format!("{}.–{}. {} {}", d0, d1, month_name(m0, de), y1)
                } else if y0 == y1 {
                    format!("{}. {} – {}. {} {}", d0, short(m0), d1, short(m1), y1)
                } else {
                    format!("{}. {} {} – {}. {} {}", d0, short(m0), y0, d1, short(m1), y1)
                }
            }
        }
    }

    /// Rebuild the occurrence cache for the visible range.
    pub fn refresh(&mut self, d: &Data) {
        let (a, b) = self.range();
        let mut occ = d.occurrences(a, b);
        if !self.filter.is_empty() {
            let q = self.filter.to_lowercase();
            occ.retain(|o| {
                let e = &d.events[o.ev];
                e.title.to_lowercase().contains(&q)
                    || e.location.to_lowercase().contains(&q)
                    || e.notes.to_lowercase().contains(&q)
            });
        }
        self.occ = occ;
    }

    pub fn set_size(&mut self, w: i32, h: i32) {
        self.w = w;
        self.h = h;
        self.clamp_scroll();
    }

    fn strip_rows(&self, d: &Data) -> i32 {
        let first = self.first_day();
        let cols = self.cols();
        let items = self.strip_items(d, first, cols);
        let lanes = span_layout(&items, first, cols).iter().map(|s| s.3 + 1).max().unwrap_or(0) as i32;
        lanes.clamp(1, 4)
    }

    fn strip_h(&self, d: &Data) -> i32 {
        6 + self.strip_rows(d) * (STRIP_ROW + 2)
    }

    fn grid_top(&self, d: &Data) -> i32 {
        HEAD_H + self.strip_h(d)
    }

    fn clamp_scroll(&mut self) {
        let max = match self.mode {
            Mode::Day | Mode::Week => (24 * HOUR_H - (self.h - HEAD_H - 28)).max(0),
            Mode::Agenda => (self.agenda_height() - self.h + 20).max(0),
            Mode::Month => 0,
        };
        self.scroll = self.scroll.clamp(0, max);
    }

    pub fn scroll_by(&mut self, dy: i32) {
        self.scroll += dy;
        self.clamp_scroll();
    }

    pub fn wheel(&mut self, dz: i32) {
        self.scroll -= dz * 40;
        self.clamp_scroll();
    }

    pub fn scroll_to_now(&mut self) {
        let m = minute_of_day(now()) as i32;
        self.scroll = (m * HOUR_H / 60 - (self.h - HEAD_H) / 3).max(0);
        self.clamp_scroll();
    }

    fn strip_items(&self, d: &Data, first: i64, cols: i64) -> Vec<(usize, i64, i64)> {
        let mut v = Vec::new();
        for (i, o) in self.occ.iter().enumerate() {
            let e = &d.events[o.ev];
            if !e.all_day {
                continue;
            }
            let (s, en) = (day_of(o.start), day_of(o.end - 1).max(day_of(o.start)));
            if en < first || s >= first + cols {
                continue;
            }
            v.push((i, s, en));
        }
        v
    }

    // ── Painting ─────────────────────────────────────────────────────────────

    pub fn paint(&mut self, c: &ui::Canvas, d: &Data) {
        let k = colors();
        c.clear(k.bg);
        self.hits.clear();
        if self.w < 100 || self.h < 100 {
            return;
        }
        match self.mode {
            Mode::Day | Mode::Week => self.paint_time_grid(c, d, &k),
            Mode::Month => self.paint_month(c, d, &k),
            Mode::Agenda => self.paint_agenda(c, d, &k),
        }
    }

    fn drag_state(&self) -> (Option<usize>, Option<(i64, i64)>) {
        // (occurrence index being dragged, its preview range)
        match self.drag {
            Some(Drag::Event { hit, active: true, new_start, new_end, .. }) => {
                let idx = self.occ.iter().position(|o| o.ev == hit.occ.ev && o.start == hit.occ.start);
                (idx, Some((new_start, new_end)))
            }
            _ => (None, None),
        }
    }

    fn paint_time_grid(&mut self, c: &ui::Canvas, d: &Data, k: &Colors) {
        let first = self.first_day();
        let cols = self.cols();
        let col_w = (self.w - GUTTER) / cols as i32;
        let strip_h = self.strip_h(d);
        let grid_top = HEAD_H + strip_h;
        let view_h = self.h - grid_top;
        let today = day_of(now());
        let (dragged, preview) = self.drag_state();
        let ds = self.drag;

        // Column backgrounds (today tint) and vertical separators.
        for ci in 0..cols {
            let x = GUTTER + ci as i32 * col_w;
            if first + ci == today {
                c.fill_rect(x, grid_top, col_w as u32, view_h as u32, k.today_bg);
            }
        }

        // Hour lines + labels, scrolled.
        for hr in 0..=24 {
            let y = grid_top + hr * HOUR_H - self.scroll;
            if y < grid_top - 1 || y > self.h {
                continue;
            }
            c.fill_rect(GUTTER - 6, y, (self.w - GUTTER + 6) as u32, 1, if hr % 24 == 0 { k.line } else { k.faint });
            if hr > 0 && hr < 24 && y - 6 >= grid_top {
                let s = format!("{:02}:00", hr);
                text(c, 8, y - 7, k.dim, 0, 11, &s);
            }
        }
        for ci in 0..=cols as i32 {
            c.fill_rect(GUTTER + ci * col_w, grid_top, 1, view_h as u32, k.faint);
        }

        // Timed events per day with overlap lanes.
        for ci in 0..cols {
            let day = first + ci;
            let x0 = GUTTER + ci as i32 * col_w;
            let mut items: Vec<(usize, i64, i64)> = Vec::new(); // occ idx, start-in-day, end-in-day (minutes)
            for (i, o) in self.occ.iter().enumerate() {
                let e = &d.events[o.ev];
                if e.all_day || Some(i) == dragged {
                    continue;
                }
                let s = o.start.max(day * MIN_PER_DAY);
                let en = o.end.min((day + 1) * MIN_PER_DAY);
                if en > s || (o.start == o.end && s >= day * MIN_PER_DAY && s < (day + 1) * MIN_PER_DAY) {
                    items.push((i, s - day * MIN_PER_DAY, (en - day * MIN_PER_DAY).max(s - day * MIN_PER_DAY + 15)));
                }
            }
            let placed = lane_layout(&items);
            for (i, s, en, lane, lanes) in placed {
                let lane_w = (col_w - 10) / lanes as i32;
                let x = x0 + 2 + lane as i32 * lane_w;
                let y = grid_top + (s as i32 * HOUR_H) / 60 - self.scroll;
                let h = (((en - s) as i32 * HOUR_H) / 60).max(14) - 1;
                let w = lane_w - 2;
                if y + h < grid_top || y > self.h {
                    continue;
                }
                let o = self.occ[i];
                self.paint_block(c, d, k, x, y, w, h, grid_top, &o, false, None);
                self.hits.push(Hit { x, y: y.max(grid_top), w, h: (h - (y.max(grid_top) - y)).max(1), occ: o, region: Region::Grid, day });
            }
        }

        // Create preview and drag ghost.
        if let Some(Drag::Create { region: Region::Grid, day0, min0, day1, min1, active: true, .. }) = ds {
            let ci = (day0 - first) as i32;
            let (a, b) = if min1 >= min0 { (min0, (min1 + SNAP).max(min0 + SNAP)) } else { (min1, min0 + SNAP) };
            let _ = day1;
            let x = GUTTER + ci * col_w + 2;
            let y = grid_top + (a as i32 * HOUR_H) / 60 - self.scroll;
            let h = (((b - a) as i32 * HOUR_H) / 60).max(14);
            let col = d.color_of(d.default_cal());
            rrect(c, x, y.max(grid_top), col_w - 10, h, 5, col);
            text(c, x + 6, y + 4, 0xFFFFFFFF, 1, 12, "(New event)");
            text(c, x + 6, y + 19, 0xFFFFFFFF, 0, 11, &format!("{} – {}", fmt_time(a), fmt_time(b)));
        }
        if let (Some(i), Some((ns, ne))) = (dragged, preview) {
            let o = self.occ[i];
            let dd = day_of(ns);
            if dd >= first && dd < first + cols {
                let ci = (dd - first) as i32;
                let x = GUTTER + ci * col_w + 2;
                let s = ns - dd * MIN_PER_DAY;
                let en = (ne - dd * MIN_PER_DAY).min(MIN_PER_DAY);
                let y = grid_top + (s as i32 * HOUR_H) / 60 - self.scroll;
                let h = (((en - s) as i32 * HOUR_H) / 60).max(14) - 1;
                let ghost = Occ { ev: o.ev, start: ns, end: ne };
                self.paint_block(c, d, k, x, y, col_w - 10, h, grid_top, &ghost, true, Some((ns, ne)));
            }
        }

        // Current-time line.
        if today >= first && today < first + cols {
            let ci = (today - first) as i32;
            let y = grid_top + (minute_of_day(now()) as i32 * HOUR_H) / 60 - self.scroll;
            if y >= grid_top && y < self.h {
                let red = 0xFFEA4335;
                c.fill_rect(GUTTER + ci * col_w, y - 1, col_w as u32, 2, red);
                c.fill_circle(GUTTER + ci * col_w, y, 5, red);
            }
        }

        // Header (opaque, painted after the scrolling grid).
        c.fill_rect(0, 0, self.w as u32, grid_top as u32, k.bg);
        c.fill_rect(0, grid_top - 1, self.w as u32, 1, k.line);
        let wk = format!("{}{}", if self.de { "KW " } else { "W" }, iso_week(first));
        text(c, 10, HEAD_H - 22, k.dim, 0, 11, &wk);
        for ci in 0..cols {
            let day = first + ci;
            let cx = GUTTER + ci as i32 * col_w + col_w / 2;
            let is_today = day == today;
            let wd = day_name(weekday(day), self.de);
            let (_, _, dn) = civil_from_days(day);
            text_centered(c, cx, 8, if is_today { k.accent } else { k.dim }, 0, 11, wd);
            if is_today {
                c.fill_circle(cx, 33, 15, k.accent);
                text_centered(c, cx, 24, 0xFFFFFFFF, 1, 17, &format!("{}", dn));
            } else {
                text_centered(c, cx, 24, k.text, 0, 17, &format!("{}", dn));
            }
            self.hits.push(Hit { x: cx - 18, y: 17, w: 36, h: 32, occ: Occ { ev: 0, start: 0, end: 0 }, region: Region::DayHead, day });
            c.fill_rect(GUTTER + ci as i32 * col_w, 0, 1, grid_top as u32, k.faint);
        }
        c.fill_rect(GUTTER + cols as i32 * col_w, 0, 1, grid_top as u32, k.faint);

        // All-day strip.
        let items = self.strip_items(d, first, cols);
        let spans = span_layout(&items, first, cols);
        let rows = self.strip_rows(d);
        let mut hidden = alloc::vec![0i32; cols as usize];
        for (i, c0, c1, lane) in spans {
            let o = self.occ[i];
            if Some(i) == dragged {
                continue;
            }
            if lane as i32 >= rows {
                for cc in c0..=c1 {
                    hidden[cc as usize] += 1;
                }
                continue;
            }
            let x = GUTTER + c0 as i32 * col_w + 2;
            let w = (c1 - c0 + 1) as i32 * col_w - 6;
            let y = HEAD_H + 3 + lane as i32 * (STRIP_ROW + 2);
            self.paint_chip(c, d, x, y, w, STRIP_ROW, &o, false);
            self.hits.push(Hit { x, y, w, h: STRIP_ROW, occ: o, region: Region::Strip, day: first + c0 });
        }
        for (cc, n) in hidden.iter().enumerate() {
            if *n > 0 {
                text(c, GUTTER + cc as i32 * col_w + 8, HEAD_H + 3 + (rows - 1) * (STRIP_ROW + 2) + 3, k.dim, 0, 11, &format!("+{}", n));
            }
        }
        if let (Some(i), Some((ns, ne))) = (dragged, preview) {
            let o = self.occ[i];
            if d.events[o.ev].all_day {
                let (s, en) = (day_of(ns), day_of(ne - 1).max(day_of(ns)));
                let c0 = (s - first).max(0);
                let c1 = (en - first).min(cols - 1);
                if c1 >= c0 {
                    let g = Occ { ev: o.ev, start: ns, end: ne };
                    self.paint_chip(c, d, GUTTER + c0 as i32 * col_w + 2, HEAD_H + 3, (c1 - c0 + 1) as i32 * col_w - 6, STRIP_ROW, &g, true);
                }
            }
        }
        if let Some(Drag::Create { region: Region::Strip, day0, day1, active: true, .. }) = ds {
            let (a, b) = if day1 >= day0 { (day0, day1) } else { (day1, day0) };
            let c0 = (a - first).max(0);
            let c1 = (b - first).min(cols - 1);
            if c1 >= c0 {
                rrect(c, GUTTER + c0 as i32 * col_w + 2, HEAD_H + 3, (c1 - c0 + 1) as i32 * col_w - 6, STRIP_ROW, 4, d.color_of(d.default_cal()));
            }
        }
        c.fill_rect(0, HEAD_H, GUTTER as u32, 1, k.faint);
    }

    /// Draw one timed event block with title/time. `ghost` draws a lifted, fully opaque copy.
    #[allow(clippy::too_many_arguments)]
    fn paint_block(&self, c: &ui::Canvas, d: &Data, k: &Colors, x: i32, y: i32, w: i32, h: i32, clip_top: i32, o: &Occ, ghost: bool, label_range: Option<(i64, i64)>) {
        let e = &d.events[o.ev];
        let base = d.color_of(e.cal);
        let hovered = self.hover == Some((o.ev, o.start));
        let col = if ghost { base } else if hovered { blend(base, 0xFFFFFFFF, 20) } else { base };
        if ghost {
            rrect(c, x - 1, y - 1, w + 2, h + 2, 6, blend(k.bg, 0xFF000000, 60));
        }
        // Clip: paint the visible part only.
        let vy = y.max(clip_top);
        let vh = (y + h) - vy;
        if vh <= 2 {
            return;
        }
        rrect(c, x, vy, w, vh, 5, col);
        let white = 0xFFFFFFFF;
        let tx = x + 6;
        let tw = w - 10;
        let title = if e.title.is_empty() { "(No title)" } else { e.title.as_str() };
        let (s, en) = label_range.unwrap_or((o.start, o.end));
        let time = format!("{} – {}", fmt_time(s), fmt_time(en));
        if y >= clip_top {
            if h >= 34 {
                text(c, tx, y + 3, white, 1, 12, &fit(title, tw, 12, 1));
                text(c, tx, y + 18, blend(col, white, 200), 0, 11, &fit(&time, tw, 11, 0));
                if h >= 52 && !e.location.is_empty() {
                    text(c, tx, y + 33, blend(col, white, 200), 0, 11, &fit(&e.location, tw, 11, 0));
                }
            } else {
                let line = format!("{}, {}", title, fmt_time(s));
                text(c, tx, y + (h - 14) / 2, white, 1, 12, &fit(&line, tw, 12, 1));
            }
        }
        if hovered || ghost {
            // Resize grips.
            let gx = x + w / 2 - 8;
            if y >= clip_top && h > 20 {
                c.fill_rect(gx, y + 2, 16, 2, blend(col, white, 160));
            }
            if h > 20 {
                c.fill_rect(gx, y + h - 4, 16, 2, blend(col, white, 160));
            }
        }
    }

    /// Single-line chip used for all-day and month events.
    fn paint_chip(&self, c: &ui::Canvas, d: &Data, x: i32, y: i32, w: i32, h: i32, o: &Occ, ghost: bool) {
        let e = &d.events[o.ev];
        let base = d.color_of(e.cal);
        let col = if ghost { base } else { base };
        if ghost {
            rrect(c, x - 1, y - 1, w + 2, h + 2, 5, blend(colors().bg, 0xFF000000, 60));
        }
        rrect(c, x, y, w, h, 4, col);
        let title = if e.title.is_empty() { "(No title)" } else { e.title.as_str() };
        text(c, x + 6, y + (h - 14) / 2, 0xFFFFFFFF, 1, 12, &fit(title, w - 10, 12, 1));
    }

    fn paint_month(&mut self, c: &ui::Canvas, d: &Data, k: &Colors) {
        let first = self.first_day();
        let rows = self.month_rows();
        let (_, anchor_m, _) = civil_from_days(self.anchor);
        let cell_w = self.w / 7;
        let cell_h = (self.h - MONTH_HEAD) / rows as i32;
        let today = day_of(now());
        let (dragged, preview) = self.drag_state();

        for wd in 0..7 {
            let s = day_name(wd, self.de);
            text_centered(c, wd as i32 * cell_w + cell_w / 2, 8, if wd >= 5 { k.dim } else { k.text }, 1, 12, s);
        }
        c.fill_rect(0, MONTH_HEAD - 1, self.w as u32, 1, k.line);

        for r in 0..rows {
            let y0 = MONTH_HEAD + r as i32 * cell_h;
            for col in 0..7i64 {
                let day = first + r * 7 + col;
                let x0 = col as i32 * cell_w;
                let (_, m, dn) = civil_from_days(day);
                if m != anchor_m || col >= 5 {
                    c.fill_rect(x0, y0, cell_w as u32, cell_h as u32, k.other_bg);
                }
                if day == today {
                    c.fill_rect(x0, y0, cell_w as u32, cell_h as u32, k.today_bg);
                }
                c.fill_rect(x0, y0, cell_w as u32, 1, k.faint);
                c.fill_rect(x0, y0, 1, cell_h as u32, k.faint);
                let label = if dn == 1 && day != today { format!("{} {}", dn, month_name(m, self.de).chars().take(3).collect::<String>()) } else { format!("{}", dn) };
                if day == today {
                    c.fill_circle(x0 + cell_w / 2, y0 + 13, 11, k.accent);
                    text_centered(c, x0 + cell_w / 2, y0 + 6, 0xFFFFFFFF, 1, 12, &label);
                } else {
                    text_centered(c, x0 + cell_w / 2, y0 + 6, if m == anchor_m { k.text } else { k.dim }, 0, 14, &label);
                }
                self.hits.push(Hit { x: x0 + cell_w / 2 - 18, y: y0 + 1, w: 36, h: 24, occ: Occ { ev: 0, start: 0, end: 0 }, region: Region::DayHead, day });
            }
            // Event spans for this week row.
            let week_first = first + r * 7;
            let mut items: Vec<(usize, i64, i64)> = Vec::new();
            for (i, o) in self.occ.iter().enumerate() {
                if Some(i) == dragged {
                    continue;
                }
                let s = day_of(o.start);
                let en = day_of(o.end - 1).max(s);
                if en < week_first || s >= week_first + 7 {
                    continue;
                }
                items.push((i, s, en));
            }
            let spans = span_layout(&items, week_first, 7);
            let max_lanes = ((cell_h - 26) / MONTH_LANE).max(0) as usize;
            let mut more = [0i32; 7];
            for (i, c0, c1, lane) in spans {
                let o = self.occ[i];
                if lane >= max_lanes {
                    for cc in c0..=c1 {
                        more[cc as usize] += 1;
                    }
                    continue;
                }
                let e = &d.events[o.ev];
                let multi = e.all_day || day_of(o.end - 1) > day_of(o.start);
                let x = c0 as i32 * cell_w + 2;
                let w = (c1 - c0 + 1) as i32 * cell_w - 5;
                let y = y0 + 26 + lane as i32 * MONTH_LANE;
                if multi {
                    self.paint_chip(c, d, x, y, w, MONTH_LANE - 2, &o, false);
                } else {
                    let col = d.color_of(e.cal);
                    c.fill_circle(x + 6, y + 8, 3, col);
                    let title = if e.title.is_empty() { "(No title)" } else { e.title.as_str() };
                    let t = format!("{} {}", fmt_time(o.start), title);
                    text(c, x + 14, y + 2, k.text, 0, 11, &fit(&t, w - 16, 11, 0));
                }
                self.hits.push(Hit { x, y, w, h: MONTH_LANE - 2, occ: o, region: Region::Month, day: week_first + c0 });
            }
            for (cc, n) in more.iter().enumerate() {
                if *n > 0 {
                    text(c, cc as i32 * cell_w + 8, y0 + 26 + max_lanes as i32 * MONTH_LANE, k.dim, 1, 11, &format!("+{} more", n));
                }
            }
        }
        c.fill_rect(0, MONTH_HEAD + rows as i32 * cell_h, self.w as u32, 1, k.faint);

        // Drag preview: highlight the target day(s).
        if let (Some(i), Some((ns, ne))) = (dragged, preview) {
            let o = self.occ[i];
            let (s, en) = (day_of(ns), day_of(ne - 1).max(day_of(ns)));
            for day in s..=en {
                let idx = day - first;
                if idx < 0 || idx >= rows * 7 {
                    continue;
                }
                let (r, col) = (idx / 7, idx % 7);
                let x = col as i32 * cell_w;
                let y = MONTH_HEAD + r as i32 * cell_h;
                c.draw_rect(x + 1, y + 1, (cell_w - 2) as u32, (cell_h - 2) as u32, k.accent, 2);
            }
            let idx = s - first;
            if idx >= 0 && idx < rows * 7 {
                let (r, col) = (idx / 7, idx % 7);
                let g = Occ { ev: o.ev, start: ns, end: ne };
                let x = col as i32 * cell_w + 2;
                let w = ((en - s).min(6 - col) + 1) as i32 * cell_w - 5;
                self.paint_chip(c, d, x, MONTH_HEAD + r as i32 * cell_h + 26, w, MONTH_LANE - 2, &g, true);
            }
        }
        if let Some(Drag::Create { region: Region::Month, day0, day1, active: true, .. }) = self.drag {
            let (a, b) = if day1 >= day0 { (day0, day1) } else { (day1, day0) };
            for day in a..=b {
                let idx = day - first;
                if idx < 0 || idx >= rows * 7 {
                    continue;
                }
                let (r, col) = (idx / 7, idx % 7);
                c.draw_rect(col as i32 * cell_w + 1, MONTH_HEAD + r as i32 * cell_h + 1, (cell_w - 2) as u32, (cell_h - 2) as u32, k.accent, 2);
            }
        }
    }

    fn agenda_height(&self) -> i32 {
        let mut h = 0;
        let mut last = i64::MIN;
        for o in &self.occ {
            let d = day_of(o.start);
            if d != last {
                h += 34;
                last = d;
            }
            h += 38;
        }
        h.max(60)
    }

    fn paint_agenda(&mut self, c: &ui::Canvas, d: &Data, k: &Colors) {
        if self.occ.is_empty() {
            text_centered(c, self.w / 2, self.h / 2 - 8, k.dim, 0, 14, if self.de { "Keine Termine" } else { "No events" });
            return;
        }
        let mut y = 8 - self.scroll;
        let mut last = i64::MIN;
        let today = day_of(now());
        let occs = self.occ.clone();
        for o in occs {
            let day = day_of(o.start).max(self.first_day());
            if day != last {
                last = day;
                if y > -34 && y < self.h {
                    let (_, m, dn) = civil_from_days(day);
                    let head = format!("{}, {}. {}", day_name(weekday(day), self.de), dn, month_name(m, self.de));
                    let col = if day == today { k.accent } else { k.text };
                    text(c, 24, y + 10, col, 1, 13, &head);
                    c.fill_rect(24, y + 30, (self.w - 48) as u32, 1, k.faint);
                }
                y += 34;
            }
            if y > -38 && y < self.h {
                let e = &d.events[o.ev];
                let col = d.color_of(e.cal);
                let hovered = self.hover == Some((o.ev, o.start));
                if hovered {
                    rrect(c, 16, y, self.w - 32, 36, 8, k.other_bg);
                }
                c.fill_rect(30, y + 5, 4, 26, col);
                let when = if e.all_day { (if self.de { "ganztägig" } else { "all day" }).into() } else { format!("{} – {}", fmt_time(o.start), fmt_time(o.end)) };
                text(c, 44, y + 3, k.dim, 0, 11, &when);
                let title = if e.title.is_empty() { "(No title)" } else { e.title.as_str() };
                text(c, 150, y + 3, k.text, 1, 13, &fit(title, self.w - 400, 13, 1));
                if !e.location.is_empty() {
                    text(c, 150, y + 19, k.dim, 0, 11, &fit(&e.location, self.w - 400, 11, 0));
                }
                let cname = d.cal(e.cal).map(|cc| cc.name.as_str()).unwrap_or("");
                let w = ui::measure_text(cname, 0, 11).0 as i32;
                text(c, self.w - 36 - w, y + 11, k.dim, 0, 11, cname);
                self.hits.push(Hit { x: 16, y: y.max(0), w: self.w - 32, h: 36, occ: o, region: Region::Agenda, day: day_of(o.start) });
            }
            y += 38;
        }
    }

    // ── Interaction ──────────────────────────────────────────────────────────

    fn col_at(&self, x: i32) -> Option<i64> {
        let cols = self.cols() as i32;
        let col_w = (self.w - GUTTER) / cols;
        if x < GUTTER {
            return None;
        }
        Some(((x - GUTTER) / col_w).clamp(0, cols - 1) as i64)
    }

    fn minute_at(&self, d: &Data, y: i32) -> i64 {
        let m = ((y - self.grid_top(d) + self.scroll) as i64 * 60) / HOUR_H as i64;
        m.clamp(0, MIN_PER_DAY - 1)
    }

    fn month_day_at(&self, x: i32, y: i32) -> Option<i64> {
        if y < MONTH_HEAD {
            return None;
        }
        let rows = self.month_rows() as i32;
        let cell_w = self.w / 7;
        let cell_h = (self.h - MONTH_HEAD) / rows;
        let col = (x / cell_w).clamp(0, 6) as i64;
        let row = (((y - MONTH_HEAD) / cell_h).clamp(0, rows - 1)) as i64;
        Some(self.first_day() + row * 7 + col)
    }

    fn hit_at(&self, x: i32, y: i32) -> Option<usize> {
        // Later hits are drawn on top.
        self.hits.iter().rposition(|h| x >= h.x && x < h.x + h.w && y >= h.y && y < h.y + h.h)
    }

    pub fn mouse_move_hover(&mut self, x: i32, y: i32) -> bool {
        if self.drag.is_some() {
            return false;
        }
        let new = self
            .hit_at(x, y)
            .filter(|&i| self.hits[i].region != Region::DayHead)
            .map(|i| (self.hits[i].occ.ev, self.hits[i].occ.start));
        if new != self.hover {
            self.hover = new;
            return true;
        }
        false
    }

    pub fn mouse_down(&mut self, d: &Data, x: i32, y: i32) -> Action {
        self.hover = None;
        match self.mode {
            Mode::Agenda => {
                if let Some(i) = self.hit_at(x, y) {
                    return Action::Edit(self.hits[i].occ);
                }
                return Action::None;
            }
            _ => {}
        }
        let grid_top = if matches!(self.mode, Mode::Day | Mode::Week) { self.grid_top(d) } else { 0 };
        let hit = self.hit_at(x, y);
        if let Some(i) = hit {
            let h = self.hits[i];
            if h.region == Region::DayHead {
                self.drag = Some(Drag::Head { day: h.day, px: x, py: y });
                return Action::None;
            }
            let e = &d.events[h.occ.ev];
            let editable = !d.cal(e.cal).is_some_and(|c| c.readonly);
            let grab = if h.region == Region::Grid && h.h >= 20 {
                if y - h.y < 6 && h.y > grid_top - 1 { Grab::Top } else if h.y + h.h - y <= 6 { Grab::Bottom } else { Grab::Body }
            } else {
                Grab::Body
            };
            let abs_press = match h.region {
                Region::Grid => h.day * MIN_PER_DAY + self.minute_at(d, y),
                _ => h.day * MIN_PER_DAY,
            };
            self.drag = Some(Drag::Event {
                hit: h,
                grab,
                px: x,
                py: y,
                abs_grab: abs_press - h.occ.start,
                active: false,
                new_start: h.occ.start,
                new_end: h.occ.end,
                editable,
            });
            return Action::None;
        }
        // Empty space: start creating.
        match self.mode {
            Mode::Day | Mode::Week => {
                if y >= grid_top {
                    if let Some(col) = self.col_at(x) {
                        let day = self.first_day() + col;
                        let min = self.minute_at(d, y) / SNAP * SNAP;
                        self.drag = Some(Drag::Create { region: Region::Grid, day0: day, min0: min, px: x, py: y, day1: day, min1: min, active: false });
                    }
                } else if y >= HEAD_H {
                    if let Some(col) = self.col_at(x) {
                        let day = self.first_day() + col;
                        self.drag = Some(Drag::Create { region: Region::Strip, day0: day, min0: 0, px: x, py: y, day1: day, min1: 0, active: false });
                    }
                }
            }
            Mode::Month => {
                if let Some(day) = self.month_day_at(x, y) {
                    self.drag = Some(Drag::Create { region: Region::Month, day0: day, min0: 9 * 60, px: x, py: y, day1: day, min1: 9 * 60, active: false });
                }
            }
            Mode::Agenda => {}
        }
        Action::None
    }

    /// Pointer moved with the button held. Returns true if a repaint is needed.
    pub fn mouse_drag(&mut self, d: &Data, x: i32, y: i32) -> bool {
        let Some(mut drag) = self.drag else { return false };
        let mut redraw = false;
        let grid_top = if matches!(self.mode, Mode::Day | Mode::Week) { self.grid_top(d) } else { 0 };
        // Edge auto-scroll while dragging in the time grid.
        if matches!(self.mode, Mode::Day | Mode::Week) && !matches!(drag, Drag::Head { .. }) {
            let before = self.scroll;
            if y < grid_top + 14 {
                self.scroll -= 14;
            } else if y > self.h - 14 {
                self.scroll += 14;
            }
            self.clamp_scroll();
            redraw |= before != self.scroll;
        }
        match &mut drag {
            Drag::Head { .. } => {}
            Drag::Event { hit, grab, px, py, abs_grab, active, new_start, new_end, editable } => {
                if !*active && ((x - *px).abs() > DRAG_THRESHOLD || (y - *py).abs() > DRAG_THRESHOLD) && *editable {
                    *active = true;
                    redraw = true;
                }
                if *active {
                    let (ns, ne) = match (hit.region, *grab) {
                        (Region::Grid, g) => {
                            let col = self.col_at(x).unwrap_or(hit.day - self.first_day());
                            let abs = (self.first_day() + col) * MIN_PER_DAY + self.minute_at(d, y);
                            match g {
                                Grab::Body => {
                                    let s = snap(abs - *abs_grab);
                                    (s, s + hit.occ.end - hit.occ.start)
                                }
                                Grab::Top => (snap(abs).min(hit.occ.end - SNAP), hit.occ.end),
                                Grab::Bottom => (hit.occ.start, snap(abs).max(hit.occ.start + SNAP)),
                            }
                        }
                        (Region::Strip, _) => {
                            let col = self.col_at(x).unwrap_or(0);
                            let delta = (self.first_day() + col) - hit.day;
                            (hit.occ.start + delta * MIN_PER_DAY, hit.occ.end + delta * MIN_PER_DAY)
                        }
                        _ => {
                            let day = self.month_day_at(x, y).unwrap_or(hit.day);
                            let delta = day - hit.day;
                            (hit.occ.start + delta * MIN_PER_DAY, hit.occ.end + delta * MIN_PER_DAY)
                        }
                    };
                    if ns != *new_start || ne != *new_end {
                        *new_start = ns;
                        *new_end = ne;
                        redraw = true;
                    }
                }
            }
            Drag::Create { region, day0, min0, px, py, day1, min1, active } => {
                if !*active && ((x - *px).abs() > DRAG_THRESHOLD || (y - *py).abs() > DRAG_THRESHOLD) {
                    *active = true;
                    redraw = true;
                }
                if *active {
                    let (nd, nm) = match region {
                        Region::Grid => (*day0, self.minute_at(d, y) / SNAP * SNAP),
                        Region::Strip => (self.col_at(x).map(|c| self.first_day() + c).unwrap_or(*day0), 0),
                        _ => (self.month_day_at(x, y).unwrap_or(*day0), *min0),
                    };
                    if nd != *day1 || nm != *min1 {
                        *day1 = nd;
                        *min1 = nm;
                        redraw = true;
                    }
                }
            }
        }
        self.drag = Some(drag);
        redraw
    }

    pub fn mouse_up(&mut self, d: &mut Data, _x: i32, _y: i32) -> Action {
        let Some(drag) = self.drag.take() else { return Action::None };
        match drag {
            Drag::Head { day, .. } => Action::GoDay(day),
            Drag::Event { hit, active, new_start, new_end, .. } => {
                if !active {
                    return Action::Edit(hit.occ);
                }
                if new_start == hit.occ.start && new_end == hit.occ.end {
                    return Action::Redraw;
                }
                let ds = new_start - hit.occ.start;
                let de = new_end - hit.occ.end;
                if d.events[hit.occ.ev].rid.is_none() && !d.events[hit.occ.ev].rule.is_none() {
                    return Action::RecurMove { occ: hit.occ, ds, de };
                }
                let mut ev = d.events[hit.occ.ev].clone();
                ev.start += ds;
                ev.end += de;
                if ev.end <= ev.start {
                    ev.end = ev.start + if ev.all_day { MIN_PER_DAY } else { SNAP };
                }
                d.upsert(ev);
                Action::Changed
            }
            Drag::Create { region, day0, min0, day1, min1, active, .. } => match region {
                Region::Grid => {
                    if !active || (min1 - min0).abs() < SNAP {
                        let s = day0 * MIN_PER_DAY + min0 / 30 * 30;
                        Action::Create { start: s, end: s + 60, all_day: false }
                    } else {
                        let (a, b) = if min1 >= min0 { (min0, min1 + SNAP) } else { (min1, min0 + SNAP) };
                        Action::Create { start: day0 * MIN_PER_DAY + a, end: day0 * MIN_PER_DAY + b, all_day: false }
                    }
                }
                Region::Month if !active || day0 == day1 => {
                    let s = day0 * MIN_PER_DAY + 9 * 60;
                    Action::Create { start: s, end: s + 60, all_day: false }
                }
                _ => {
                    let (a, b) = if day1 >= day0 { (day0, day1) } else { (day1, day0) };
                    Action::Create { start: a * MIN_PER_DAY, end: (b + 1) * MIN_PER_DAY, all_day: true }
                }
            },
        }
    }

    pub fn cancel_drag(&mut self) {
        self.drag = None;
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
}

fn snap(m: i64) -> i64 {
    (m + SNAP / 2).div_euclid(SNAP) * SNAP
}

/// Side-by-side lanes for overlapping events within one day.
/// Input: (occ idx, start, end). Output: (occ idx, start, end, lane, lane count of its cluster).
fn lane_layout(items: &[(usize, i64, i64)]) -> Vec<(usize, i64, i64, usize, usize)> {
    let mut sorted: Vec<(usize, i64, i64)> = items.to_vec();
    sorted.sort_by(|a, b| a.1.cmp(&b.1).then(b.2.cmp(&a.2)));
    let mut out: Vec<(usize, i64, i64, usize, usize)> = Vec::new();
    let mut cluster_start = 0usize;
    let mut lane_end: Vec<i64> = Vec::new();
    let mut cluster_end = i64::MIN;
    for (i, s, e) in sorted {
        if !out.is_empty() && s >= cluster_end {
            // Previous cluster is complete: every member shares its lane count.
            let lanes = lane_end.len().max(1);
            for o in out[cluster_start..].iter_mut() {
                o.4 = lanes;
            }
            cluster_start = out.len();
            lane_end.clear();
            cluster_end = i64::MIN;
        }
        let lane = match lane_end.iter().position(|&le| le <= s) {
            Some(l) => l,
            None => {
                lane_end.push(0);
                lane_end.len() - 1
            }
        };
        lane_end[lane] = e;
        cluster_end = cluster_end.max(e);
        out.push((i, s, e, lane, 1));
    }
    let lanes = lane_end.len().max(1);
    for o in out[cluster_start..].iter_mut() {
        o.4 = lanes;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_events_share_lanes() {
        let r = lane_layout(&[(0, 540, 600), (1, 560, 620), (2, 700, 760)]);
        let by = |i: usize| r.iter().find(|x| x.0 == i).copied().unwrap();
        assert_eq!((by(0).3, by(0).4), (0, 2));
        assert_eq!((by(1).3, by(1).4), (1, 2));
        assert_eq!((by(2).3, by(2).4), (0, 1));
    }
    #[test]
    fn lane_is_reused_after_gap() {
        let r = lane_layout(&[(0, 0, 60), (1, 30, 90), (2, 60, 120)]);
        let by = |i: usize| r.iter().find(|x| x.0 == i).copied().unwrap();
        assert_eq!(by(2).3, 0);
        assert_eq!(by(2).4, 2);
    }
}
