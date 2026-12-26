//! anyOS Calendar — day / week / month / agenda views with drag & drop editing and
//! CalDAV / ICS synchronisation.
#![no_std]
#![no_main]

anyos_std::entry!(main);

mod caldav;
mod data;
mod date;
mod dialogs;
mod ics;
mod graph;
mod model;
mod oauth;
mod secrets;
mod sync;
mod view;
mod xml;

use anyos_std::i18n::either;
use alloc::{format, string::String, vec::Vec};
use data::Data;
use date::*;
use dialogs::{AccountDlg, Editor, Pending, RecurDlg};
use libanyui_client as ui;
use model::*;
use view::{blend, Action, Mode, View};

const SIDE: i32 = 222;
const CORAL: u32 = 0xffe64a4f;
const TOOLBAR_H: i32 = 66;
const STATUS_H: i32 = 24;
/// Below this width the date gets a row of its own above the buttons.
const NARROW: i32 = 780;

/// The names of the four views.
fn views() -> &'static str {
    either("Day|Week|Month|Agenda", "Tag|Woche|Monat|Agenda")
}
/// Below this height the list of calendars takes the place of the month.
const MONTH_MIN_H: i32 = 372;
/// Fits a screen of 1024x768 at 150 %.
const MIN_W: u32 = 620;
const MIN_H: u32 = 370;

/// Top of the list of calendars in a sidebar of height `h`
fn list_top(h: i32) -> i32 {
    if h < MONTH_MIN_H { 16 } else { 62 + 6 * 26 + 18 }
}
const AUTO_SYNC_MS: u32 = 5 * 60 * 1000;

pub struct App {
    pub win: ui::Window,
    pub data: Data,
    pub view: View,
    canvas: ui::Canvas,
    side: ui::Canvas,
    create: ui::Button,
    title: ui::Label,
    title_width: i32,
    today_btn: ui::Button,
    prev: ui::IconButton,
    next: ui::IconButton,
    seg: ui::SegmentedControl,
    search: ui::SearchField,
    status: ui::Label,
    bar: ui::View,
    top: ui::View,
    pub editor: Option<Editor>,
    pub account: Option<AccountDlg>,
    pub recur: Option<RecurDlg>,
    mini_anchor: i64,
    upcoming: Vec<(i32, Occ)>,
    before_search: Option<Mode>,
    status_ticks: u32,
    last_auto_sync: u32,
    last_accounts_check: u32,
    last_minute: i64,
}

anyos_std::global_app_state!(App);

impl App {
    // ── Layout ───────────────────────────────────────────────────────────────

    fn layout(&mut self) {
        let (w, h) = self.win.get_size();
        let (w, h) = (w as i32, h as i32);
        self.bar.set_position(0, 0);
        self.bar.set_size(SIDE as u32, h as u32);
        self.create.set_position(16, 14);
        self.create.set_size((SIDE - 32) as u32, 34);
        self.search.set_position(16, 58);
        self.search.set_size((SIDE - 32) as u32, 30);
        self.side.set_position(0, 98);
        self.side.set_size(SIDE as u32, (h - 98).max(1) as u32);

        self.top.set_position(SIDE, 0);
        let narrow = w < NARROW;
        let top_h = if narrow { TOOLBAR_H + 26 } else { TOOLBAR_H };
        let row = if narrow { 52 } else { 18 };
        self.top.set_size((w - SIDE) as u32, top_h as u32);
        let right = w - 16;
        let today_w = (ui::measure_text(either("Today", "Heute"), 0, 14).0 as i32 + 20).max(72);
        // All segments are as wide as the longest name needs, "Settimana" for example.
        let longest = views().split('|').map(|name| ui::measure_text(name, 0, 14).0 as i32).max().unwrap_or(0);
        let needed = (longest + 18) * 4;
        let seg_w = if narrow { needed.clamp(218, (w - SIDE - 112 - today_w).max(218)) } else { needed.max(if w < 960 { 218 } else { 246 }) } as u32;
        self.seg.set_size(seg_w, 30);
        self.seg.set_position(right - seg_w as i32, row);
        let x = if narrow { SIDE + 20 } else { right - seg_w as i32 - 84 - today_w };
        self.prev.set_position(x, row);
        self.prev.set_size(28, 30);
        self.today_btn.set_position(x + 32, row);
        self.today_btn.set_size(today_w as u32, 30);
        self.next.set_position(x + 36 + today_w, row);
        self.next.set_size(28, 30);
        self.title.set_position(SIDE + 20, if narrow { 10 } else { 17 });
        self.title_width = (if narrow { right - SIDE - 20 } else { x - SIDE - 25 }).max(1);
        self.title.set_size(self.title_width as u32, 34);

        let cw = (w - SIDE).max(100);
        let ch = (h - top_h - STATUS_H).max(100);
        self.canvas.set_position(SIDE, top_h);
        self.canvas.set_size(cw as u32, ch as u32);
        self.status.set_position(SIDE + 12, h - STATUS_H + 3);
        self.status.set_size((cw - 24) as u32, 18);
        self.view.set_size(cw, ch);
        self.redraw();
        self.paint_side();
    }

    pub fn set_status(&mut self, s: &str) {
        self.status.set_text(anyos_std::i18n::t(s));
        self.status_ticks = 20;
    }

    // ── Painting ─────────────────────────────────────────────────────────────

    pub fn redraw(&mut self) {
        let title = self.view.title();
        let width = self.title_width;
        let size = if ui::measure_text(&title, 1, 23).0 as i32 > width { 17 } else { 23 };
        self.title.set_font_size(size);
        self.title.set_text(&view::fit(&title, width, size as u16, 1));
        self.view.paint(&self.canvas, &self.data);
    }

    pub fn refresh_view(&mut self) {
        self.view.refresh(&self.data);
        self.redraw();
    }

    pub fn refresh_sidebar(&mut self) {
        self.paint_side();
    }

    fn paint_side(&mut self) {
        let c = &self.side;
        let tc = ui::theme::colors();
        let (w, h) = (SIDE, c.get_height() as i32);
        c.clear(tc.sidebar_bg);
        let today = data::today();
        c.fill_rect(w - 1, 0, 1, h as u32, tc.separator);
        self.upcoming.clear();

        if h >= MONTH_MIN_H {
            self.paint_month(today);
        }

        // Calendar list.
        let y0 = list_top(h);
        c.draw_text(18, y0, tc.text_secondary, 1, 12, either("My calendars", "Meine Kalender"));
        c.draw_text(w - 34, y0 - 4, tc.text_secondary, 1, 20, "+");
        if h >= MONTH_MIN_H {
            c.fill_rect(16, y0 - 14, (w - 32) as u32, 1, tc.separator);
        }
        let mut bottom = y0 + 26;
        for (i, cal) in self.data.calendars.iter().enumerate() {
            let y = y0 + 26 + i as i32 * 28;
            if y > h - 80 {
                break;
            }
            bottom = y + 28;
            if cal.visible {
                view::rrect(c, 18, y + 2, 16, 16, 4, cal.color);
                c.draw_text(21, y + 1, 0xFFFFFFFF, 1, 13, "✓");
            } else {
                c.draw_rect(18, y + 2, 16, 16, cal.color, 2);
            }
            let tag = match cal.kind {
                Kind::CalDav => " ⇅",
                Kind::Ics => " ⤓",
                Kind::Microsoft => " · 365",
                Kind::Local => "",
            };
            let name = format!("{}{}", cal.name, tag);
            c.draw_text(44, y + 2, tc.text, 0, 13, &view::fit(&name, w - 86, 13, 0));
            for dx in [0, 6, 12] {
                c.fill_circle(w - 34 + dx, y + 10, 2, tc.text_secondary);
            }
        }
        // A short, actionable agenda follows the selected date.
        let mut row = bottom + 42;
        if row + 46 < h - 74 {
            c.fill_rect(16, bottom + 6, (w - 32) as u32, 1, tc.separator);
            c.draw_text(18, bottom + 18, tc.text_secondary, 1, 12,
                either("Up next", "Nächste Termine"));
            let anchor = self.view.anchor;
            let now = data::now();
            for occ in self.data.occurrences(anchor, anchor + 7) {
                if anchor == today && occ.end <= now { continue; }
                if row + 46 >= h - 74 { break; }
                let e = &self.data.events[occ.ev];
                let color = self.data.color_of(e.cal);
                view::rrect(c, 14, row, w - 28, 44, 9, blend(tc.sidebar_bg, color, 22));
                view::rrect(c, 21, row + 8, 3, 28, 1, color);
                let label = if e.title.is_empty() { either("Untitled", "Ohne Titel") } else { &e.title };
                c.draw_text(31, row + 5, tc.text, 1, 12, &view::fit(label, w - 54, 12, 1));
                let day = day_of(occ.start);
                let wd = day_name(weekday(day));
                let when = if e.all_day { either("All day", "Ganztägig").into() } else { fmt_time(occ.start) };
                c.draw_text(31, row + 23, tc.text_secondary, 0, 11, &format!("{}  ·  {}", wd, when));
                self.upcoming.push((row, occ));
                row += 50;
            }
            if self.upcoming.is_empty() {
                c.draw_text(18, row + 3, tc.text_secondary, 0, 12,
                    either("No events for 7 days", "7 Tage ohne Termine"));
            }
        }
        // Footer actions.
        c.fill_rect(14, h - 48, (w - 28) as u32, 1, tc.separator);
        c.draw_text(18, h - 36, tc.text, 0, 13, either("Sync now", "Jetzt synchronisieren"));
    }

    /// The small month above the list of calendars
    fn paint_month(&self, today: i64) {
        let c = &self.side;
        let tc = ui::theme::colors();
        let w = SIDE;
        let (y, m, _) = civil_from_days(self.mini_anchor);
        c.draw_text(18, 8, tc.text, 1, 14, &format!("{} {}", month_name(m), y));
        c.draw_text(w - 62, 6, tc.text_secondary, 1, 18, "‹");
        c.draw_text(w - 34, 6, tc.text_secondary, 1, 18, "›");
        let cell_w = (w - 20) / 7;
        for wd in 0..7u32 {
            let s: String = day_name(wd).chars().take(2).collect();
            let tw = ui::measure_text(&s, 0, 10).0 as i32;
            c.draw_text(10 + wd as i32 * cell_w + (cell_w - tw) / 2, 36, tc.text_secondary, 0, 10, &s);
        }
        let first = week_start(days_from_civil(y, m, 1));
        let sel_start = match self.view.mode {
            Mode::Week => week_start(self.view.anchor),
            _ => self.view.anchor,
        };
        let sel_len = if self.view.mode == Mode::Week { 7 } else { 1 };
        let mut busy = [None; 42];
        for occ in self.data.occurrences(first, first + 42) {
            let start = day_of(occ.start).max(first);
            let end = day_of(occ.end - 1).min(first + 41);
            for day in start..=end {
                busy[(day-first) as usize].get_or_insert(self.data.color_of(self.data.events[occ.ev].cal));
            }
        }
        for r in 0..6 {
            for col in 0..7 {
                let day = first + r * 7 + col;
                let (_, dm, dn) = civil_from_days(day);
                let cx = 10 + col as i32 * cell_w + cell_w / 2;
                let cy = 62 + r as i32 * 26;
                if day >= sel_start && day < sel_start + sel_len {
                    let mark = blend(tc.sidebar_bg, tc.accent, 40);
                    if sel_len == 1 {
                        c.fill_circle(cx, cy, 11, mark);
                    } else {
                        // The week is one strip with round ends.
                        let left = if col == 0 { cx } else { 10 + col as i32 * cell_w };
                        let right = if col == 6 { cx } else { 10 + (col as i32 + 1) * cell_w };
                        c.fill_rect(left, cy - 11, (right - left) as u32, 23, mark);
                        if col == 0 || col == 6 {
                            c.fill_circle(cx, cy, 11, mark);
                        }
                    }
                }
                let mut col_txt = if dm == m { tc.text } else { tc.text_disabled };
                if day == today {
                    c.fill_circle(cx, cy, 11, CORAL);
                    col_txt = 0xFFFFFFFF;
                }
                if let Some(color) = busy[(day-first) as usize] {
                    c.fill_circle(cx, cy + 10, 2, color);
                }
                let s = format!("{}", dn);
                let tw = ui::measure_text(&s, 0, 11).0 as i32;
                c.draw_text(cx - tw / 2, cy - 7, col_txt, 0, 11, &s);
            }
        }
    }

    fn side_click(&mut self, x: i32, y: i32) {
        let h = self.side.get_height() as i32;
        let w = SIDE;
        if (14..w - 14).contains(&x) {
            if let Some(&(_, occ)) = self.upcoming.iter().find(|(top, _)| y >= *top && y < *top + 44) {
                self.handle(Action::Edit(occ));
                return;
            }
        }
        // Mini-month navigation.
        let month = h >= MONTH_MIN_H;
        if month && y < 30 {
            if x > w - 70 && x < w - 44 {
                self.mini_anchor = add_months(self.mini_anchor, -1);
            } else if x >= w - 44 {
                self.mini_anchor = add_months(self.mini_anchor, 1);
            }
            self.paint_side();
            return;
        }
        let cell_w = (w - 20) / 7;
        if month && (50..50 + 6 * 26).contains(&y) && x >= 10 {
            let (yy, mm, _) = civil_from_days(self.mini_anchor);
            let first = week_start(days_from_civil(yy, mm, 1));
            let col = ((x - 10) / cell_w).clamp(0, 6) as i64;
            let row = ((y - 50) / 26) as i64;
            self.view.anchor = first + row * 7 + col;
            self.refresh_view();
            self.paint_side();
            return;
        }
        let y0 = list_top(h);
        if y >= y0 - 6 && y < y0 + 20 && x > w - 44 {
            AccountDlg::open(None);
            return;
        }
        if y >= y0 + 24 && y < h - 80 {
            let i = ((y - (y0 + 24)) / 28) as usize;
            if let Some(cal) = self.data.calendars.get(i) {
                let id = cal.id;
                if x > w - 44 {
                    AccountDlg::open(Some(id));
                } else {
                    let c = self.data.calendars.iter_mut().find(|c| c.id == id).unwrap();
                    c.visible = !c.visible;
                    self.data.changed = true;
                    self.data.save();
                    self.refresh_view();
                    self.paint_side();
                }
            }
            return;
        }
        if y >= h - 44 {
            self.sync_all();
        }
    }

    // ── Data changes ─────────────────────────────────────────────────────────

    /// Called after any modification: persists, repaints and queues uploads.
    pub fn after_edit(&mut self, touched: &[u32]) {
        self.data.save();
        for &id in touched {
            if self.data.cal(id).is_some_and(|c| c.kind == Kind::CalDav) {
                sync::request(&self.data, id);
            }
        }
        self.refresh_view();
        self.paint_side();
    }

    fn sync_all(&mut self) {
        self.last_accounts_check = anyos_std::sys::uptime_ms();
        sync::submit(sync::Job::Accounts(true));
        let ids: Vec<u32> = self.data.calendars.iter().filter(|c| !matches!(c.kind, Kind::Local | Kind::Microsoft)).map(|c| c.id).collect();
        for id in ids {
            sync::request(&self.data, id);
        }
        self.set_status(either("Synchronising…", "Synchronisiere…"));
    }

    fn tick(&mut self) {
        match oauth::poll() {
            oauth::Poll::Done(g) => AccountDlg::signed_in(g),
            oauth::Poll::Failed(m) => AccountDlg::sign_in_failed(m),
            _ => {}
        }
        // Worker results.
        let mut changed = false;
        let mut msg: Option<String> = None;
        for out in sync::drain() {
            match out {
                sync::Outcome::Accounts(Ok(ref accounts), false) if
                    self.data.calendars.iter().filter(|c| c.kind == Kind::Microsoft).count() == accounts.len()
                    && accounts.iter().all(|a| self.data.calendars.iter().any(|c| c.kind == Kind::Microsoft && c.url == a.id)) => continue,
                sync::Outcome::Discovered(r) => AccountDlg::discovered(r),
                sync::Outcome::Accounts(Ok(accounts), force) => {
                    let before = self.data.calendars.len();
                    sync::apply(&mut self.data, sync::Outcome::Accounts(Ok(accounts), force));
                    if before != self.data.calendars.len() || !force {
                        msg = Some(String::from(either("Internet accounts updated", "Internetaccounts aktualisiert")));
                        changed = true;
                    }
                }
                other => {
                    if let Some(w) = sync::apply(&mut self.data, other) {
                        msg = Some(w);
                    }
                    changed = true;
                }
            }
        }
        if changed {
            self.data.save();
            self.refresh_view();
            self.paint_side();
            if !sync::busy() {
                let t = fmt_time(data::now());
                self.set_status(&msg.unwrap_or_else(|| anyos_std::i18n::tf("Synchronised {}", &[&t])));
            } else if let Some(m) = msg {
                self.set_status(&m);
            }
        }
        // Auto sync.
        let up = anyos_std::sys::uptime_ms();
        if up.wrapping_sub(self.last_auto_sync) > AUTO_SYNC_MS && !sync::busy() {
            self.last_auto_sync = up;
            self.sync_all_quiet();
        } else if up.wrapping_sub(self.last_accounts_check) > 30_000 && !sync::busy() {
            self.last_accounts_check = up;
            sync::submit(sync::Job::Accounts(false));
        }
        // Status fades out.
        if self.status_ticks > 0 {
            self.status_ticks -= 1;
            if self.status_ticks == 0 && !sync::busy() {
                self.status.set_text("");
            }
        }
        // Moving "now" line / day change.
        let now_min = data::now();
        if now_min != self.last_minute && !self.view.dragging() {
            self.last_minute = now_min;
            self.paint_side();
            self.redraw();
        }
    }

    fn sync_all_quiet(&mut self) {
        self.last_accounts_check = anyos_std::sys::uptime_ms();
        sync::submit(sync::Job::Accounts(true));
        let ids: Vec<u32> = self.data.calendars.iter().filter(|c| !matches!(c.kind, Kind::Local | Kind::Microsoft)).map(|c| c.id).collect();
        for id in ids {
            sync::request(&self.data, id);
        }
    }

    fn new_event(&mut self, start: i64, end: i64, all_day: bool) {
        let uid = self.data.new_uid();
        let cal = self.data.default_cal();
        let ev = Event::new(uid, cal, start, end, all_day);
        Editor::open(ev, true);
    }

    fn set_mode(&mut self, mode: Mode) {
        self.view.mode = mode;
        self.view.scroll = 0;
        if matches!(mode, Mode::Day | Mode::Week) {
            self.view.scroll_to_now();
        }
        self.refresh_view();
        self.paint_side();
    }

    fn go(&mut self, dir: i64) {
        self.view.shift(dir);
        self.mini_anchor = self.view.anchor;
        self.refresh_view();
        self.paint_side();
    }

    fn go_today(&mut self) {
        self.view.anchor = data::today();
        self.mini_anchor = self.view.anchor;
        if matches!(self.view.mode, Mode::Day | Mode::Week) {
            self.view.scroll_to_now();
        }
        self.refresh_view();
        self.paint_side();
    }

    fn handle(&mut self, a: Action) {
        match a {
            Action::None => {}
            Action::Redraw => self.redraw(),
            Action::Edit(occ) => {
                if let Some(e) = self.data.events.get(occ.ev) {
                    let mut ev = e.clone();
                    let series = ev.rid.is_none() && !ev.rule.is_none();
                    if series {
                        // Show the clicked instance, not the first one of the series.
                        ev.start = occ.start;
                        ev.end = occ.end;
                    }
                    self.redraw();
                    Editor::open(ev, false);
                    if series {
                        if let Some(ed) = self.editor.as_mut() {
                            ed.occ = Some((occ.start, occ.end));
                        }
                    }
                }
            }
            Action::RecurMove { occ, ds, de } => {
                self.redraw();
                if let Some(e) = self.data.events.get(occ.ev) {
                    RecurDlg::open(
                        Pending::Drag { uid: e.uid.clone(), occ_start: occ.start, occ_end: occ.end, ds, de },
                        false,
                    );
                }
            }
            Action::Create { start, end, all_day } => {
                self.redraw();
                self.new_event(start, end, all_day);
            }
            Action::Changed => {
                // Every calendar that still owes an upload gets synchronised.
                let mut touched: Vec<u32> = Vec::new();
                for e in self.data.events.iter().filter(|e| e.dirty) {
                    if !touched.contains(&e.cal) {
                        touched.push(e.cal);
                    }
                }
                self.after_edit(&touched);
            }
            Action::GoDay(day) => {
                self.view.anchor = day;
                self.view.mode = Mode::Day;
                self.seg.set_state(0);
                self.mini_anchor = day;
                self.refresh_view();
                self.paint_side();
            }
        }
    }
}

fn main() {
    if !ui::init() || !libhttp_client::init() {
        return;
    }
    anyos_std::i18n::init();
    let tc = ui::theme::colors();

    let (screen_w, screen_h) = ui::screen_size();
    let width = screen_w.saturating_sub(48).clamp(MIN_W, 1200);
    let height = screen_h.saturating_sub(158).clamp(MIN_H, 810);
    let win = ui::Window::new(either("Calendar", "Kalender"), -1, -1, width, height);
    win.set_min_size(MIN_W, MIN_H);

    let bar = ui::View::new();
    bar.set_color(tc.sidebar_bg);
    win.add(&bar);
    let create = ui::Button::new(either("+  New event", "+  Neuer Termin"));
    create.set_color(tc.accent);
    win.add(&create);
    let side = ui::Canvas::new(SIDE as u32, 600);
    win.add(&side);

    let top = ui::View::new();
    top.set_color(tc.window_bg);
    win.add(&top);
    let today_btn = ui::Button::new(either("Today", "Heute"));
    win.add(&today_btn);
    let prev = ui::IconButton::new("");
    prev.set_system_icon("chevron-left", ui::IconType::Outline, tc.text, 20);
    win.add(&prev);
    let next = ui::IconButton::new("");
    next.set_system_icon("chevron-right", ui::IconType::Outline, tc.text, 20);
    win.add(&next);
    let title = ui::Label::new("");
    title.set_font(1);
    title.set_font_size(20);
    title.set_text_color(tc.text);
    win.add(&title);
    let search = ui::SearchField::new();
    search.set_placeholder(either("Search", "Suchen"));
    win.add(&search);
    let seg = ui::SegmentedControl::new(views());
    seg.set_state(2);
    win.add(&seg);

    let canvas = ui::Canvas::new(800, 600);
    canvas.set_interactive(true);
    win.add(&canvas);
    let status = ui::Label::new("");
    status.set_font_size(12);
    status.set_text_color(tc.text_secondary);
    win.add(&status);

    let mut data = Data::load(data::data_path());
    data.save();
    let mut view = View::new(800, 600);
    view.scroll_to_now();
    let mini_anchor = view.anchor;

    unsafe {
        APP = Some(App {
            win,
            data,
            view,
            canvas,
            side,
            create,
            title,
            title_width: 1,
            today_btn,
            prev,
            next,
            seg,
            search,
            status,
            bar,
            top,
            editor: None,
            account: None,
            recur: None,
            mini_anchor,
            upcoming: Vec::new(),
            before_search: None,
            status_ticks: 0,
            last_auto_sync: anyos_std::sys::uptime_ms(),
            last_accounts_check: anyos_std::sys::uptime_ms(),
            last_minute: 0,
        });
    }
    let a = app();
    a.layout();
    a.refresh_view();
    a.paint_side();

    // Toolbar.
    a.today_btn.on_click(|_| app().go_today());
    a.prev.on_click(|_| app().go(-1));
    a.next.on_click(|_| app().go(1));
    a.create.on_click(|_| {
        let a = app();
        let day = a.view.anchor;
        let now = data::now();
        let h = if day_of(now) == day { (minute_of_day(now) / 60 + 1).min(22) } else { 9 };
        a.new_event(day * MIN_PER_DAY + h * 60, day * MIN_PER_DAY + (h + 1) * 60, false);
    });
    a.seg.on_active_changed(|e| app().set_mode(Mode::from_index(e.index)));
    a.search.on_text_changed(|e| {
        let mut buf = [0u8; 256];
        let n = ui::Control::from_id(e.id).get_text(&mut buf) as usize;
        let q = core::str::from_utf8(&buf[..n.min(256)]).unwrap_or("").trim();
        let a = app();
        if q != a.view.filter {
            a.view.filter = q.into();
            if !q.is_empty() && a.view.mode != Mode::Agenda {
                a.before_search = Some(a.view.mode);
                a.view.mode = Mode::Agenda;
                a.seg.set_state(3);
            } else if q.is_empty() {
                if let Some(mode) = a.before_search.take() {
                    a.seg.set_state(mode.index());
                    a.set_mode(mode);
                    return;
                }
            }
            a.view.scroll = 0;
            a.refresh_view();
        }
    });

    // Main canvas.
    a.canvas.on_mouse_down(|x, y, b| {
        if b != 1 {
            return;
        }
        let a = app();
        let act = a.view.mouse_down(&a.data, x, y);
        a.handle(act);
    });
    a.canvas.on_draw(|x, y, _| {
        let a = app();
        if a.view.mouse_drag(&a.data, x, y) {
            a.redraw();
        }
    });
    a.canvas.on_mouse_move(|x, y| {
        let a = app();
        if a.view.dragging() {
            if a.view.mouse_drag(&a.data, x, y) {
                a.redraw();
            }
        } else if a.view.mouse_move_hover(x, y) {
            a.redraw();
        }
    });
    a.canvas.on_mouse_up(|x, y, _| {
        let a = app();
        if !a.view.dragging() {
            return;
        }
        let act = a.view.mouse_up(&mut a.data, x, y);
        a.handle(act);
    });
    a.canvas.on_wheel(|dz| {
        let a = app();
        a.view.wheel(dz);
        a.redraw();
    });

    // Sidebar.
    a.side.on_mouse_down(|x, y, b| {
        if b == 1 {
            app().side_click(x, y);
        }
    });

    a.win.on_resize(|_| app().layout());
    a.win.on_theme_changed(|_| app().redraw());
    a.win.on_key_down(|e| {
        let a = app();
        if e.keycode == ui::KEY_ESCAPE {
            a.view.cancel_drag();
            a.redraw();
            return;
        }
        if e.keycode == ui::KEY_F5 {
            a.sync_all();
            return;
        }
        match e.keycode {
            ui::KEY_PAGE_UP => {
                a.view.scroll_by(-(a.view.h * 3 / 4));
                a.redraw();
                return;
            }
            ui::KEY_PAGE_DOWN => {
                a.view.scroll_by(a.view.h * 3 / 4);
                a.redraw();
                return;
            }
            ui::KEY_HOME => {
                a.view.scroll_to_now();
                a.redraw();
                return;
            }
            _ => {}
        }
        if e.ctrl() {
            match e.keycode {
                ui::KEY_LEFT => a.go(-1),
                ui::KEY_RIGHT => a.go(1),
                _ if e.char_code > 0x7f => {},
                _ => match (e.char_code as u8).to_ascii_lowercase() {
                    b't' => a.go_today(),
                    b'n' => {
                        let day = a.view.anchor;
                        a.new_event(day * MIN_PER_DAY + 9 * 60, day * MIN_PER_DAY + 10 * 60, false);
                    }
                    digit @ b'1'..=b'4' => {
                        let mode = Mode::from_index((digit - b'1') as u32);
                        a.seg.set_state(mode.index());
                        a.set_mode(mode);
                    }
                    _ => {}
                },
            }
        }
    });
    a.win.on_close(|_| {
        let a = app();
        a.data.save();
        ui::quit();
    });

    ui::set_timer(500, || app().tick());
    // First sync shortly after start.
    app().sync_all_quiet();
    ui::run();
}
