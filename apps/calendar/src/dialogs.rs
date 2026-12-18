//! Modal dialogs: event editor, account / calendar dialog, settings.
use crate::data::{now, PALETTE, ZONES};
use crate::date::*;
use crate::model::*;
use alloc::{format, string::String, vec::Vec};
use libanyui_client as ui;
use ui::Widget;

fn tx(w: &impl Widget) -> String {
    let mut buf = [0u8; 2048];
    let n = ui::Control::from_id(w.id()).get_text(&mut buf) as usize;
    String::from(core::str::from_utf8(&buf[..n.min(buf.len())]).unwrap_or(""))
}

fn label(win: &ui::Window, s: &str, x: i32, y: i32, w: u32) -> ui::Label {
    let l = ui::Label::new(s);
    l.set_position(x, y);
    l.set_size(w, 18);
    l.set_font_size(12);
    l.set_text_color(ui::theme::colors().text_secondary);
    win.add(&l);
    l
}

fn field(win: &ui::Window, x: i32, y: i32, w: u32) -> ui::TextField {
    let f = ui::TextField::new();
    f.set_position(x, y);
    f.set_size(w, 28);
    win.add(&f);
    f
}

fn button(win: &ui::Window, s: &str, x: i32, y: i32, w: u32) -> ui::Button {
    let b = ui::Button::new(s);
    b.set_position(x, y);
    b.set_size(w, 30);
    win.add(&b);
    b
}

fn set_date(p: &ui::DatePicker, day: i64) {
    let (y, m, d) = civil_from_days(day);
    p.set_date(d, m, y as u32);
}

fn get_date(p: &ui::DatePicker) -> i64 {
    days_from_civil(p.year() as i32, p.month().clamp(1, 12), p.day().clamp(1, 31))
}

const REPEAT: &str = "Does not repeat|Daily|Weekly|Monthly|Yearly";
const ENDS: &str = "Never|After N times|On date";
const REMIND: &str = "None|At time of event|5 minutes before|10 minutes before|15 minutes before|30 minutes before|1 hour before|1 day before";
const REMIND_MIN: [i32; 8] = [-1, 0, 5, 10, 15, 30, 60, 1440];

pub struct Editor {
    pub win: ui::Window,
    ev: Event,
    is_new: bool,
    readonly: bool,
    title: ui::TextField,
    cal: ui::DropDown,
    cal_ids: Vec<u32>,
    allday: ui::Checkbox,
    sdate: ui::DatePicker,
    stime: ui::TimePicker,
    edate: ui::DatePicker,
    etime: ui::TimePicker,
    rep: ui::DropDown,
    ends: ui::DropDown,
    ends_label: ui::Label,
    count: ui::TextField,
    until: ui::DatePicker,
    rem: ui::DropDown,
    loc: ui::TextField,
    notes: ui::TextArea,
    // Last known start, used to keep the duration when the start moves.
    last_start: i64,
}

impl Editor {
    pub fn open(ev: Event, is_new: bool) {
        let a = crate::app();
        if let Some(old) = a.editor.take() {
            old.win.destroy();
        }
        let cal_rec = a.data.cal(ev.cal);
        let readonly = cal_rec.is_some_and(|c| c.readonly);
        let win = ui::Window::new(if is_new { "New event" } else { "Edit event" }, -1, -1, 480, 612);
        win.set_modal(&a.win);
        let tc = ui::theme::colors();
        let _ = tc;

        let title = field(&win, 20, 16, 440);
        title.set_placeholder("Add title");
        title.set_text(&ev.title);

        label(&win, "Calendar", 20, 56, 100);
        let names: Vec<&str> = a.data.calendars.iter().filter(|c| !c.readonly || c.id == ev.cal).map(|c| c.name.as_str()).collect();
        let cal_ids: Vec<u32> = a.data.calendars.iter().filter(|c| !c.readonly || c.id == ev.cal).map(|c| c.id).collect();
        let cal = ui::DropDown::new(&names.join("|"));
        cal.set_position(130, 52);
        cal.set_size(330, 28);
        cal.set_selected_index(cal_ids.iter().position(|&i| i == ev.cal).unwrap_or(0) as u32);
        win.add(&cal);

        let allday = ui::Checkbox::new("All day");
        allday.set_position(130, 92);
        allday.set_size(200, 24);
        ui::Control::from_id(allday.id()).set_state(ev.all_day as u32);
        win.add(&allday);

        label(&win, "Starts", 20, 130, 100);
        let (sd, ed) = (day_of(ev.start), day_of(if ev.all_day { ev.end - 1 } else { ev.end }));
        let sdate = ui::DatePicker::new();
        sdate.set_position(130, 126);
        sdate.set_size(150, 28);
        set_date(&sdate, sd);
        win.add(&sdate);
        let stime = ui::TimePicker::new();
        stime.set_position(290, 126);
        stime.set_size(90, 28);
        stime.set_time((minute_of_day(ev.start) / 60) as u32, (minute_of_day(ev.start) % 60) as u32);
        win.add(&stime);

        label(&win, "Ends", 20, 168, 100);
        let edate = ui::DatePicker::new();
        edate.set_position(130, 164);
        edate.set_size(150, 28);
        set_date(&edate, ed);
        win.add(&edate);
        let etime = ui::TimePicker::new();
        etime.set_position(290, 164);
        etime.set_size(90, 28);
        etime.set_time((minute_of_day(ev.end) / 60) as u32, (minute_of_day(ev.end) % 60) as u32);
        win.add(&etime);
        stime.set_visible(!ev.all_day);
        etime.set_visible(!ev.all_day);

        label(&win, "Repeat", 20, 208, 100);
        let rep = ui::DropDown::new(REPEAT);
        rep.set_position(130, 204);
        rep.set_size(200, 28);
        rep.set_selected_index(match ev.rule.freq {
            Freq::None => 0,
            Freq::Daily => 1,
            Freq::Weekly => 2,
            Freq::Monthly => 3,
            Freq::Yearly => 4,
        });
        win.add(&rep);

        let ends_label = label(&win, "Ends", 20, 246, 100);
        let ends = ui::DropDown::new(ENDS);
        ends.set_position(130, 242);
        ends.set_size(150, 28);
        ends.set_selected_index(if ev.rule.count > 0 { 1 } else if ev.rule.until != i64::MAX { 2 } else { 0 });
        win.add(&ends);
        let count = field(&win, 290, 242, 60);
        count.set_text(&format!("{}", ev.rule.count.max(1)));
        let until = ui::DatePicker::new();
        until.set_position(290, 242);
        until.set_size(150, 28);
        set_date(&until, if ev.rule.until != i64::MAX { ev.rule.until } else { sd + 30 });
        win.add(&until);

        label(&win, "Reminder", 20, 286, 100);
        let rem = ui::DropDown::new(REMIND);
        rem.set_position(130, 282);
        rem.set_size(200, 28);
        rem.set_selected_index(REMIND_MIN.iter().position(|&m| m == ev.reminder).unwrap_or(0) as u32);
        win.add(&rem);

        label(&win, "Location", 20, 326, 100);
        let loc = field(&win, 130, 322, 330);
        loc.set_text(&ev.location);

        label(&win, "Notes", 20, 366, 100);
        let notes = ui::TextArea::new();
        notes.set_position(130, 362);
        notes.set_size(330, 130);
        notes.set_text(&ev.notes);
        win.add(&notes);

        let save = button(&win, "Save", 360, 530, 100);
        let cancel = button(&win, "Cancel", 250, 530, 100);
        let delete = button(&win, "Delete", 20, 530, 100);
        delete.set_visible(!is_new && !readonly);
        save.set_enabled(!readonly);
        if readonly {
            let l = label(&win, "This calendar is read-only.", 130, 500, 330);
            l.set_text_color(0xFFEA4335);
        }

        let ed = Editor { win, ev, is_new, readonly, title, cal, cal_ids, allday, sdate, stime, edate, etime, rep, ends, ends_label, count, until, rem, loc, notes, last_start: 0 };
        ed.update_visibility();
        a.editor = Some(ed);
        let e = a.editor.as_mut().unwrap();
        e.last_start = e.read_start();

        e.allday.on_checked_changed(|_| {
            if let Some(e) = crate::app().editor.as_mut() {
                e.update_visibility();
            }
        });
        e.rep.on_selection_changed(|_| {
            if let Some(e) = crate::app().editor.as_mut() {
                e.update_visibility();
            }
        });
        e.ends.on_selection_changed(|_| {
            if let Some(e) = crate::app().editor.as_mut() {
                e.update_visibility();
            }
        });
        let keep = |_: &ui::ValueChangedEvent| {
            if let Some(e) = crate::app().editor.as_mut() {
                e.keep_duration();
            }
        };
        e.sdate.on_changed(keep);
        e.stime.on_changed(keep);
        save.on_click(|_| Editor::save());
        cancel.on_click(|_| Editor::close());
        delete.on_click(|_| Editor::delete());
        e.win.on_close(|_| {
            crate::app().editor = None;
        });
        e.title.focus();
    }

    fn all_day(&self) -> bool {
        ui::Control::from_id(self.allday.id()).get_state() != 0
    }

    fn update_visibility(&self) {
        let ad = self.all_day();
        self.stime.set_visible(!ad);
        self.etime.set_visible(!ad);
        let repeating = self.rep.selected_index() != 0;
        let ends = self.ends.selected_index();
        self.ends.set_visible(repeating);
        self.ends_label.set_visible(repeating);
        self.count.set_visible(repeating && ends == 1);
        self.until.set_visible(repeating && ends == 2);
    }

    fn read_start(&self) -> i64 {
        let day = get_date(&self.sdate);
        if self.all_day() { day * MIN_PER_DAY } else { day * MIN_PER_DAY + self.stime.hour() as i64 * 60 + self.stime.minute() as i64 }
    }

    /// Moving the start shifts the end by the same amount (like Google Calendar).
    fn keep_duration(&mut self) {
        let start = self.read_start();
        let delta = start - self.last_start;
        if delta != 0 {
            let end_day = get_date(&self.edate);
            let end = end_day * MIN_PER_DAY + self.etime.hour() as i64 * 60 + self.etime.minute() as i64 + delta;
            set_date(&self.edate, day_of(end));
            self.etime.set_time((minute_of_day(end) / 60) as u32, (minute_of_day(end) % 60) as u32);
            self.last_start = start;
        }
    }

    pub fn close() {
        let a = crate::app();
        if let Some(e) = a.editor.take() {
            e.win.destroy();
        }
    }

    pub fn delete() {
        let a = crate::app();
        let Some(e) = a.editor.take() else { return };
        e.win.destroy();
        if let Some(i) = a.data.event_index(&e.ev.uid) {
            let cal = a.data.events[i].cal;
            a.data.delete_event(i);
            a.after_edit(&[cal]);
        }
    }

    pub fn save() {
        let a = crate::app();
        let Some(e) = a.editor.take() else { return };
        if e.readonly {
            a.editor = Some(e);
            return;
        }
        let mut ev = e.ev.clone();
        ev.title = tx(&e.title);
        ev.location = tx(&e.loc);
        ev.notes = tx(&e.notes);
        let new_cal = e.cal_ids.get(e.cal.selected_index() as usize).copied().unwrap_or(ev.cal);
        let old_cal = ev.cal;
        ev.all_day = e.all_day();
        let sday = get_date(&e.sdate);
        let eday = get_date(&e.edate);
        if ev.all_day {
            ev.start = sday * MIN_PER_DAY;
            ev.end = (eday.max(sday) + 1) * MIN_PER_DAY;
        } else {
            ev.start = sday * MIN_PER_DAY + e.stime.hour() as i64 * 60 + e.stime.minute() as i64;
            ev.end = eday * MIN_PER_DAY + e.etime.hour() as i64 * 60 + e.etime.minute() as i64;
            if ev.end <= ev.start {
                ev.end = ev.start + 15;
            }
        }
        ev.reminder = REMIND_MIN.get(e.rem.selected_index() as usize).copied().unwrap_or(-1);
        // Recurrence: only touch the rule if the user actually changed it.
        let freq = match e.rep.selected_index() {
            1 => Freq::Daily,
            2 => Freq::Weekly,
            3 => Freq::Monthly,
            4 => Freq::Yearly,
            _ => Freq::None,
        };
        let ends = e.ends.selected_index();
        let count: u32 = tx(&e.count).trim().parse().unwrap_or(1).clamp(1, 999);
        let until = if ends == 2 { get_date(&e.until) } else { i64::MAX };
        let new_count = if ends == 1 { count } else { 0 };
        let unchanged = freq == ev.rule.freq && new_count == ev.rule.count && until == ev.rule.until;
        if freq == Freq::None {
            ev.rule = Rule::none();
        } else if !unchanged {
            ev.rule.freq = freq;
            ev.rule.count = new_count;
            ev.rule.until = until;
            ev.rule.raw = String::new();
            if freq != Freq::Weekly {
                ev.rule.byday = 0;
            }
        }
        let mut touched = alloc::vec![new_cal];
        if new_cal != old_cal && !e.is_new {
            // The calendar changed: remove from the old one, create a fresh resource in the new one.
            if let Some(i) = a.data.event_index(&ev.uid) {
                a.data.delete_event(i);
            }
            ev.uid = a.data.new_uid();
            ev.href = String::new();
            ev.etag = String::new();
            touched.push(old_cal);
        }
        ev.cal = new_cal;
        e.win.destroy();
        a.data.upsert(ev);
        a.after_edit(&touched);
    }
}

// ── Account / calendar dialog ────────────────────────────────────────────────

pub struct AccountDlg {
    pub win: ui::Window,
    edit: Option<u32>,
    kind: ui::DropDown,
    name: ui::TextField,
    url: ui::TextField,
    user: ui::TextField,
    pass: ui::TextField,
    status: ui::Label,
    swatches: Vec<ui::Label>,
    color: usize,
    ok: ui::Button,
}

impl AccountDlg {
    pub fn open(edit: Option<u32>) {
        let a = crate::app();
        if let Some(old) = a.account.take() {
            old.win.destroy();
        }
        let existing = edit.and_then(|id| a.data.cal(id)).cloned();
        let win = ui::Window::new(if edit.is_some() { "Calendar settings" } else { "Add calendar" }, -1, -1, 500, 470);
        win.set_modal(&a.win);

        label(&win, "Type", 20, 24, 100);
        let kind = ui::DropDown::new("CalDAV account (iCloud, Nextcloud, Fastmail…)|Subscribe to ICS / webcal URL|Local calendar");
        kind.set_position(130, 20);
        kind.set_size(350, 28);
        kind.set_selected_index(match existing.as_ref().map(|c| c.kind) {
            Some(Kind::Ics) => 1,
            Some(Kind::Local) => 2,
            _ => 0,
        });
        kind.set_enabled(existing.is_none());
        win.add(&kind);

        label(&win, "Name", 20, 66, 100);
        let name = field(&win, 130, 62, 350);
        label(&win, "URL", 20, 106, 100);
        let url = field(&win, 130, 102, 350);
        url.set_placeholder("https://caldav.example.com/dav/");
        label(&win, "User", 20, 146, 100);
        let user = field(&win, 130, 142, 350);
        label(&win, "Password", 20, 186, 100);
        let pass = field(&win, 130, 182, 350);
        pass.set_password_mode(true);

        let color = existing.as_ref().and_then(|c| PALETTE.iter().position(|&p| p == c.color)).unwrap_or(a.data.calendars.len() % PALETTE.len());
        label(&win, "Color", 20, 232, 100);
        let mut swatches = Vec::new();
        for (i, &c) in PALETTE.iter().enumerate() {
            let s = ui::Label::new(if i == color { "✓" } else { "" });
            s.set_position(130 + i as i32 * 35, 228);
            s.set_size(28, 28);
            s.set_color(c);
            s.set_text_color(0xFFFFFFFF);
            s.set_font_size(15);
            s.on_click(move |_| {
                if let Some(d) = crate::app().account.as_mut() {
                    d.color = i;
                    for (j, sw) in d.swatches.iter().enumerate() {
                        sw.set_text(if j == i { "✓" } else { "" });
                    }
                }
            });
            win.add(&s);
            swatches.push(s);
        }

        let status = label(&win, "", 20, 280, 460);
        status.set_size(460, 60);
        let ok = button(&win, if edit.is_some() { "Save" } else { "Add" }, 380, 400, 100);
        let cancel = button(&win, "Cancel", 270, 400, 100);
        let remove = button(&win, "Remove", 20, 400, 100);
        remove.set_visible(edit.is_some());
        let sync = button(&win, "Sync now", 130, 400, 100);
        sync.set_visible(edit.is_some() && existing.as_ref().is_some_and(|c| c.kind != Kind::Local));

        if let Some(c) = &existing {
            name.set_text(&c.name);
            url.set_text(&c.url);
            user.set_text(&c.user);
            pass.set_text(&c.pass);
            if c.last_sync > 0 {
                let (y, m, d, hh, mm) = split(c.last_sync);
                status.set_text(&format!("Last synchronised {:02}.{:02}.{} {:02}:{:02}", d, m, y, hh, mm));
            }
        }

        a.account = Some(AccountDlg { win, edit, kind, name, url, user, pass, status, swatches, color, ok });
        let d = a.account.as_mut().unwrap();
        d.apply_kind();
        d.kind.on_selection_changed(|_| {
            if let Some(d) = crate::app().account.as_mut() {
                d.apply_kind();
            }
        });
        d.ok.on_click(|_| AccountDlg::submit());
        cancel.on_click(|_| AccountDlg::close());
        remove.on_click(|_| {
            let a = crate::app();
            if let Some(d) = a.account.take() {
                d.win.destroy();
                if let Some(id) = d.edit {
                    a.data.remove_calendar(id);
                    a.after_edit(&[]);
                    a.refresh_sidebar();
                }
            }
        });
        sync.on_click(|_| {
            let a = crate::app();
            if let Some(id) = a.account.as_ref().and_then(|d| d.edit) {
                crate::sync::request(&a.data, id);
                a.set_status("Synchronising…");
            }
        });
        d.win.on_close(|_| {
            crate::app().account = None;
        });
    }

    fn apply_kind(&self) {
        let k = self.kind.selected_index();
        let remote = k == 0;
        self.url.set_visible(k != 2);
        self.user.set_visible(k != 2);
        self.pass.set_visible(k != 2);
        self.url.set_placeholder(if k == 1 { "webcal://calendar.example.com/feed.ics" } else { "https://caldav.example.com/dav/" });
        self.ok.set_text(if self.edit.is_some() { "Save" } else if remote { "Connect" } else { "Add" });
        if self.edit.is_none() && self.name.id() != 0 && k == 2 && tx(&self.name).is_empty() {
            self.name.set_text("New calendar");
        }
    }

    pub fn close() {
        if let Some(d) = crate::app().account.take() {
            d.win.destroy();
        }
    }

    pub fn set_status(&self, s: &str) {
        self.status.set_text(s);
    }

    pub fn submit() {
        let a = crate::app();
        let Some(d) = a.account.as_ref() else { return };
        let kind = d.kind.selected_index();
        let name = tx(&d.name);
        let url: String = tx(&d.url).trim().into();
        let (user, pass) = (tx(&d.user), tx(&d.pass));
        let color = PALETTE[d.color.min(PALETTE.len() - 1)];

        if let Some(id) = d.edit {
            if let Some(c) = a.data.calendars.iter_mut().find(|c| c.id == id) {
                if !name.trim().is_empty() {
                    c.name = name.trim().into();
                }
                c.color = color;
                if c.kind != Kind::Local {
                    c.url = url;
                    c.user = user;
                    c.pass = pass;
                }
                a.data.changed = true;
            }
            AccountDlg::close();
            a.after_edit(&[]);
            a.refresh_sidebar();
            return;
        }
        match kind {
            0 => {
                if url.is_empty() {
                    d.set_status("Enter the server URL.");
                    return;
                }
                d.set_status("Connecting and looking for calendars…");
                d.ok.set_enabled(false);
                crate::sync::submit(crate::sync::Job::Discover { url, user, pass });
            }
            1 => {
                if url.is_empty() {
                    d.set_status("Enter the calendar URL.");
                    return;
                }
                let mut c = Calendar::local(0, if name.trim().is_empty() { "Subscribed calendar" } else { name.trim() }, color);
                c.kind = Kind::Ics;
                c.readonly = true;
                c.url = crate::caldav::normalize_url(&url);
                c.user = user;
                c.pass = pass;
                let id = a.data.add_calendar(c);
                AccountDlg::close();
                a.after_edit(&[]);
                a.refresh_sidebar();
                crate::sync::request(&a.data, id);
                a.set_status("Synchronising…");
            }
            _ => {
                let id = a.data.add_calendar(Calendar::local(0, if name.trim().is_empty() { "New calendar" } else { name.trim() }, color));
                let _ = id;
                AccountDlg::close();
                a.after_edit(&[]);
                a.refresh_sidebar();
            }
        }
    }

    /// Called when the discovery job finished.
    pub fn discovered(res: Result<Vec<crate::caldav::Found>, String>) {
        let a = crate::app();
        let Some(d) = a.account.as_ref() else { return };
        d.ok.set_enabled(true);
        match res {
            Err(m) => d.set_status(&m),
            Ok(found) => {
                let (user, pass) = (tx(&d.user), tx(&d.pass));
                let mut added = Vec::new();
                for f in found {
                    if a.data.calendars.iter().any(|c| c.url == f.url) {
                        continue;
                    }
                    let mut c = Calendar::local(0, &f.name, f.color);
                    c.kind = Kind::CalDav;
                    c.url = f.url;
                    c.user = user.clone();
                    c.pass = pass.clone();
                    added.push(a.data.add_calendar(c));
                }
                AccountDlg::close();
                a.after_edit(&[]);
                a.refresh_sidebar();
                for id in added {
                    crate::sync::request(&a.data, id);
                }
                a.set_status("Synchronising…");
            }
        }
    }
}

// ── Settings ─────────────────────────────────────────────────────────────────

pub fn open_settings() {
    let a = crate::app();
    let win = ui::Window::new("Calendar settings", -1, -1, 440, 190);
    win.set_modal(&a.win);
    label(&win, "Time zone", 20, 28, 100);
    let items: Vec<&str> = ZONES.iter().map(|z| z.0).collect();
    let dd = ui::DropDown::new(&items.join("|"));
    dd.set_position(130, 24);
    dd.set_size(290, 28);
    dd.set_selected_index(a.data.zone as u32);
    win.add(&dd);
    let hint = label(&win, "Used to convert times from synchronised calendars.", 20, 66, 400);
    hint.set_size(400, 40);
    let ok = button(&win, "OK", 320, 130, 100);
    let w2 = ui::Window::from_id(win.id());
    ok.on_click(move |_| {
        let a = crate::app();
        a.data.zone = dd.selected_index() as usize;
        a.data.changed = true;
        w2.destroy();
        a.after_edit(&[]);
    });
    let _ = now();
}
