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
mod model;
mod oauth;
mod secrets;
mod sync;
mod view;
mod xml;

use alloc::{format, string::String, vec::Vec};
use data::Data;
use date::*;
use dialogs::{AccountDlg, Editor, Pending, RecurDlg};
use libanyui_client as ui;
use model::*;
use view::{blend, Action, Mode, View};

const SIDE: i32 = 248;
const TOOLBAR_H: i32 = 58;
const STATUS_H: i32 = 24;
const AUTO_SYNC_MS: u32 = 5 * 60 * 1000;

pub struct App {
    pub win: ui::Window,
    pub data: Data,
    pub view: View,
    canvas: ui::Canvas,
    side: ui::Canvas,
    create: ui::Button,
    title: ui::Label,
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
    status_ticks: u32,
    last_auto_sync: u32,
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
        self.create.set_size(150, 38);
        self.search.set_position(16, 62);
        self.search.set_size((SIDE - 32) as u32, 30);
        self.side.set_position(0, 104);
        self.side.set_size(SIDE as u32, (h - 104) as u32);

        self.top.set_position(SIDE, 0);
        self.top.set_size((w - SIDE) as u32, TOOLBAR_H as u32);
        self.today_btn.set_position(SIDE + 16, 14);
        self.today_btn.set_size(80, 32);
        self.prev.set_position(SIDE + 108, 15);
        self.prev.set_size(30, 30);
        self.next.set_position(SIDE + 140, 15);
        self.next.set_size(30, 30);
        self.title.set_position(SIDE + 184, 14);
        let right = w - 16;
        self.seg.set_size(260, 30);
        self.seg.set_position(right - 260, 15);
        let title_w = (right - 260 - 12 - (SIDE + 184)).clamp(120, 420);
        self.title.set_size(title_w as u32, 32);

        let cw = (w - SIDE).max(100);
        let ch = (h - TOOLBAR_H - STATUS_H).max(100);
        self.canvas.set_position(SIDE, TOOLBAR_H);
        self.canvas.set_size(cw as u32, ch as u32);
        self.status.set_position(SIDE + 12, h - STATUS_H + 3);
        self.status.set_size((cw - 24) as u32, 18);
        self.view.set_size(cw, ch);
        self.redraw();
        self.paint_side();
    }

    pub fn set_status(&mut self, s: &str) {
        self.status.set_text(s);
        self.status_ticks = 20;
    }

    // ── Painting ─────────────────────────────────────────────────────────────

    pub fn redraw(&mut self) {
        self.title.set_text(&self.view.title());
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
        let de = self.view.de;
        let today = data::today();

        // Mini month.
        let (y, m, _) = civil_from_days(self.mini_anchor);
        c.draw_text(18, 8, tc.text, 1, 14, &format!("{} {}", month_name(m, de), y));
        c.draw_text(w - 62, 6, tc.text_secondary, 1, 18, "‹");
        c.draw_text(w - 34, 6, tc.text_secondary, 1, 18, "›");
        let cell_w = (w - 20) / 7;
        for wd in 0..7u32 {
            let s: String = day_name(wd, de).chars().take(2).collect();
            let tw = ui::measure_text(&s, 0, 10).0 as i32;
            c.draw_text(10 + wd as i32 * cell_w + (cell_w - tw) / 2, 36, tc.text_secondary, 0, 10, &s);
        }
        let first = week_start(days_from_civil(y, m, 1));
        let sel_start = match self.view.mode {
            Mode::Week => week_start(self.view.anchor),
            _ => self.view.anchor,
        };
        let sel_len = if self.view.mode == Mode::Week { 7 } else { 1 };
        for r in 0..6 {
            for col in 0..7 {
                let day = first + r * 7 + col;
                let (_, dm, dn) = civil_from_days(day);
                let cx = 10 + col as i32 * cell_w + cell_w / 2;
                let cy = 62 + r as i32 * 26;
                if day >= sel_start && day < sel_start + sel_len && self.view.mode != Mode::Month {
                    c.fill_rect(10 + col as i32 * cell_w, cy - 11, cell_w as u32, 22, blend(tc.sidebar_bg, tc.accent, 40));
                }
                let mut col_txt = if dm == m { tc.text } else { tc.text_disabled };
                if day == today {
                    c.fill_circle(cx, cy, 11, tc.accent);
                    col_txt = 0xFFFFFFFF;
                }
                let s = format!("{}", dn);
                let tw = ui::measure_text(&s, 0, 11).0 as i32;
                c.draw_text(cx - tw / 2, cy - 7, col_txt, 0, 11, &s);
            }
        }

        // Calendar list.
        let y0 = 62 + 6 * 26 + 18;
        c.draw_text(18, y0, tc.text_secondary, 1, 12, if de { "Meine Kalender" } else { "My calendars" });
        c.draw_text(w - 34, y0 - 4, tc.text_secondary, 1, 20, "+");
        for (i, cal) in self.data.calendars.iter().enumerate() {
            let y = y0 + 26 + i as i32 * 28;
            if y > h - 80 {
                break;
            }
            if cal.visible {
                c.fill_rect(18, y + 2, 16, 16, cal.color);
                c.draw_text(21, y + 1, 0xFFFFFFFF, 1, 13, "✓");
            } else {
                c.draw_rect(18, y + 2, 16, 16, cal.color, 2);
            }
            let tag = match cal.kind {
                Kind::CalDav => " ⇅",
                Kind::Ics => " ⤓",
                Kind::Local => "",
            };
            let name = format!("{}{}", cal.name, tag);
            c.draw_text(44, y + 2, tc.text, 0, 13, &name);
            for dx in [0, 6, 12] {
                c.fill_circle(w - 34 + dx, y + 10, 2, tc.text_secondary);
            }
        }
        // Footer actions.
        c.fill_rect(14, h - 74, (w - 28) as u32, 1, tc.separator);
        c.draw_text(18, h - 62, tc.text, 0, 13, if de { "Jetzt synchronisieren" } else { "Sync now" });
        c.draw_text(18, h - 36, tc.text, 0, 13, if de { "Einstellungen" } else { "Settings" });
    }

    fn side_click(&mut self, x: i32, y: i32) {
        let h = self.side.get_height() as i32;
        let w = SIDE;
        // Mini-month navigation.
        if y < 30 {
            if x > w - 70 && x < w - 44 {
                self.mini_anchor = add_months(self.mini_anchor, -1);
            } else if x >= w - 44 {
                self.mini_anchor = add_months(self.mini_anchor, 1);
            }
            self.paint_side();
            return;
        }
        let cell_w = (w - 20) / 7;
        if (50..50 + 6 * 26).contains(&y) && x >= 10 {
            let (yy, mm, _) = civil_from_days(self.mini_anchor);
            let first = week_start(days_from_civil(yy, mm, 1));
            let col = ((x - 10) / cell_w).clamp(0, 6) as i64;
            let row = ((y - 50) / 26) as i64;
            self.view.anchor = first + row * 7 + col;
            self.refresh_view();
            self.paint_side();
            return;
        }
        let y0 = 62 + 6 * 26 + 18;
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
        if y >= h - 70 && y < h - 46 {
            self.sync_all();
        } else if y >= h - 44 {
            dialogs::open_settings();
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
        let ids: Vec<u32> = self.data.calendars.iter().filter(|c| c.kind != Kind::Local).map(|c| c.id).collect();
        if ids.is_empty() {
            self.set_status(if self.view.de { "Keine Online-Kalender eingerichtet." } else { "No online calendars configured." });
            return;
        }
        for id in ids {
            sync::request(&self.data, id);
        }
        self.set_status(if self.view.de { "Synchronisiere…" } else { "Synchronising…" });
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
                sync::Outcome::Discovered(r) => AccountDlg::discovered(r),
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
                self.set_status(&msg.unwrap_or_else(|| format!("Synchronised {}", t)));
            } else if let Some(m) = msg {
                self.set_status(&m);
            }
        }
        // Auto sync.
        let up = anyos_std::sys::uptime_ms();
        if up.wrapping_sub(self.last_auto_sync) > AUTO_SYNC_MS && !sync::busy() {
            self.last_auto_sync = up;
            self.sync_all_quiet();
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
            self.redraw();
        }
    }

    fn sync_all_quiet(&mut self) {
        let ids: Vec<u32> = self.data.calendars.iter().filter(|c| c.kind != Kind::Local).map(|c| c.id).collect();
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
    let de = anyos_std::i18n::lang() != "en";

    let win = ui::Window::new("Calendar", -1, -1, 1100, 700);
    win.set_min_size(900, 560);

    let bar = ui::View::new();
    bar.set_color(tc.sidebar_bg);
    win.add(&bar);
    let create = ui::Button::new(if de { "+  Termin" } else { "+  Create" });
    win.add(&create);
    let side = ui::Canvas::new(SIDE as u32, 600);
    win.add(&side);

    let top = ui::View::new();
    top.set_color(tc.window_bg);
    win.add(&top);
    let today_btn = ui::Button::new(if de { "Heute" } else { "Today" });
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
    search.set_placeholder(if de { "Suchen" } else { "Search" });
    win.add(&search);
    let seg = ui::SegmentedControl::new(if de { "Tag|Woche|Monat|Agenda" } else { "Day|Week|Month|Agenda" });
    seg.set_state(1);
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
    let mut view = View::new(800, 600, de);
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
            status_ticks: 0,
            last_auto_sync: anyos_std::sys::uptime_ms(),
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
        let day = a.view.anchor.max(data::today().min(a.view.anchor));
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
                a.view.mode = Mode::Agenda;
                a.seg.set_state(3);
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
                k => match (k as u8).to_ascii_lowercase() {
                    b't' => a.go_today(),
                    b'n' => {
                        let day = a.view.anchor;
                        a.new_event(day * MIN_PER_DAY + 9 * 60, day * MIN_PER_DAY + 10 * 60, false);
                    }
                    b'1' => { a.seg.set_state(0); a.set_mode(Mode::Day) }
                    b'2' => { a.seg.set_state(1); a.set_mode(Mode::Week) }
                    b'3' => { a.seg.set_state(2); a.set_mode(Mode::Month) }
                    b'4' => { a.seg.set_state(3); a.set_mode(Mode::Agenda) }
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
