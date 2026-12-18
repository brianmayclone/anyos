// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Dialogs for the delivery features: the list of waiting messages (outbox
//! and snoozed) and the out-of-office setup.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::format;
use core::cell::RefCell;

use libanyui_client as anyui;
use libanyui_client::Widget;

use crate::extras::{self, Vacation};
use crate::outbox;
use crate::ui::style::{Kind, Pill};

fn t(s: &str) -> &str {
    anyos_std::i18n::t(s)
}

#[derive(Clone, Copy)]
enum Row {
    Queued(u32),
    Snoozed(usize),
}

fn clip(s: &str, max: usize) -> String {
    let mut out = String::new();
    for (n, c) in s.chars().enumerate() {
        if n >= max {
            out.push('~');
            break;
        }
        out.push(if c.is_control() { ' ' } else { c });
    }
    out
}

fn fill(grid: &anyui::DataGrid, rows: &Rc<RefCell<Vec<Row>>>) {
    let x = extras::get();
    let mut list: Vec<Row> = Vec::new();
    let mut cells: Vec<[String; 4]> = Vec::new();
    for q in &x.queue {
        list.push(Row::Queued(q.id));
        let kind = if q.scheduled { t("Scheduled") } else { t("Sending") };
        let note = if q.error.is_empty() { String::new() } else { format!("  ({})", clip(&q.error, 40)) };
        cells.push([
            String::from(kind),
            outbox::when_text(q.send_at),
            clip(&q.subject, 60),
            format!("{}{}", clip(&q.to_text, 40), note),
        ]);
    }
    for (i, s) in x.snoozed.iter().enumerate() {
        list.push(Row::Snoozed(i));
        let who = crate::app()
            .config
            .accounts
            .iter()
            .find(|a| a.id == s.account_id)
            .map(|a| String::from(a.label()))
            .unwrap_or_default();
        cells.push([String::from(t("Snoozed")), outbox::when_text(s.until), clip(&s.subject, 60), who]);
    }
    grid.set_row_count(cells.len() as u32);
    for (r, c) in cells.iter().enumerate() {
        for (i, text) in c.iter().enumerate() {
            grid.set_cell(r as u32, i as u32, text);
        }
    }
    *rows.borrow_mut() = list;
}

/// Window with the scheduled / waiting messages and the snoozed ones.
pub(crate) fn open_pending() {
    let colors = crate::tc();
    let win = anyui::Window::new(t("Outbox and snoozed messages"), -1, -1, 700, 420);
    win.set_color(colors.window_bg);
    let v = anyui::View::new();
    v.set_dock(anyui::DOCK_FILL);
    v.set_color(colors.window_bg);
    win.add(&v);
    let grid = anyui::DataGrid::new(668, 300);
    grid.set_position(16, 16);
    grid.set_columns(&[
        anyui::ColumnDef::new(t("State")).width(90),
        anyui::ColumnDef::new(t("When")).width(130),
        anyui::ColumnDef::new(t("Subject")).width(260),
        anyui::ColumnDef::new(t("To / Account")).width(170),
    ]);
    grid.set_row_height(26);
    grid.set_header_height(24);
    grid.set_color(colors.card_bg);
    grid.set_text_color(colors.text);
    v.add(&grid);
    let rows: Rc<RefCell<Vec<Row>>> = Rc::new(RefCell::new(Vec::new()));
    fill(&grid, &rows);

    let b_edit = Pill::new(&v, 16, 332, 200, 32, t("Edit or cancel send"), Kind::Secondary);
    let b_now = Pill::new(&v, 224, 332, 150, 32, t("Send / show now"), Kind::Secondary);
    let b_close = Pill::new(&v, 582, 332, 100, 32, t("Close"), Kind::Primary);
    {
        let rows = rows.clone();
        b_edit.on_click(move |_| {
            let sel = grid.selected_row() as usize;
            let row = rows.borrow().get(sel).copied();
            match row {
                Some(Row::Queued(id)) => outbox::reopen(id),
                Some(Row::Snoozed(i)) => {
                    let x = extras::get();
                    if i < x.snoozed.len() {
                        x.snoozed.remove(i);
                        x.save();
                        crate::apply_filters();
                    }
                }
                None => {}
            }
            fill(&grid, &rows);
        });
    }
    {
        let rows = rows.clone();
        b_now.on_click(move |_| {
            let sel = grid.selected_row() as usize;
            let row = rows.borrow().get(sel).copied();
            match row {
                Some(Row::Queued(id)) => {
                    if let Some(q) = extras::get().queue.iter_mut().find(|q| q.id == id) {
                        q.send_at = 0;
                        q.retry_at = 0;
                    }
                    outbox::tick();
                }
                Some(Row::Snoozed(i)) => {
                    if let Some(s) = extras::get().snoozed.get(i).cloned() {
                        crate::snooze::wake(s.uid, &s.account_id, &s.folder, false);
                    }
                }
                None => {}
            }
            fill(&grid, &rows);
        });
    }
    b_close.on_click(move |_| win.destroy());
    win.on_close(|_| {});
}

fn lbl(p: &anyui::View, text: &str, y: i32) {
    let l = anyui::Label::new(text);
    l.set_position(16, y + 3);
    l.set_size(110, 20);
    l.set_text_color(crate::tc().text_secondary);
    p.add(&l);
}

/// Out-of-office setup for one account.
pub(crate) fn open_vacation(start_idx: usize) {
    let colors = crate::tc();
    let a = crate::app();
    if a.config.accounts.is_empty() {
        return;
    }
    let win = anyui::Window::new(t("Out of office"), -1, -1, 540, 470);
    win.set_color(colors.window_bg);
    let v = anyui::View::new();
    v.set_dock(anyui::DOCK_FILL);
    v.set_color(colors.window_bg);
    win.add(&v);

    let names: Vec<String> = a.config.accounts.iter().map(|x| x.label().replace('|', " ")).collect();
    lbl(&v, t("Account"), 12);
    let acc = anyui::DropDown::new(&names.join("|"));
    acc.set_position(130, 12);
    acc.set_size(394, 26);
    acc.set_selected_index(start_idx.min(names.len() - 1) as u32);
    v.add(&acc);

    let on = anyui::Checkbox::new(t("Answer incoming mail automatically"));
    on.set_position(16, 50);
    on.set_size(500, 22);
    v.add(&on);
    lbl(&v, t("From (date)"), 82);
    let from = anyui::TextField::new();
    from.set_position(130, 82);
    from.set_size(150, 26);
    from.set_placeholder("YYYY-MM-DD");
    v.add(&from);
    lbl(&v, t("Until (date)"), 114);
    let to = anyui::TextField::new();
    to.set_position(130, 114);
    to.set_size(150, 26);
    to.set_placeholder("YYYY-MM-DD");
    v.add(&to);
    lbl(&v, t("Subject"), 150);
    let subject = anyui::TextField::new();
    subject.set_position(130, 150);
    subject.set_size(394, 26);
    subject.set_placeholder(t("Out of office"));
    v.add(&subject);
    lbl(&v, t("Message"), 188);
    let body = anyui::TextArea::new();
    body.set_position(130, 188);
    body.set_size(394, 150);
    v.add(&body);
    let note = anyui::Label::new(t("anyMail answers while it is running. Every sender gets one answer per week. Mailing lists and automatic mail are never answered."));
    note.set_position(16, 350);
    note.set_size(508, 44);
    note.set_text_color(colors.text_secondary);
    v.add(&note);
    let save = Pill::new(&v, 310, 410, 100, 32, t("Save"), Kind::Primary);
    let cancel = Pill::new(&v, 420, 410, 104, 32, t("Cancel"), Kind::Secondary);

    let load = move || {
        let a = crate::app();
        let idx = acc.selected_index() as usize;
        let Some(account) = a.config.accounts.get(idx) else { return };
        let vac = extras::get().vacation(&account.id).cloned().unwrap_or_default();
        on.set_state(vac.enabled as u32);
        from.set_text(&vac.from);
        to.set_text(&vac.to);
        subject.set_text(&vac.subject);
        body.set_text(&vac.body);
    };
    load();
    acc.on_selection_changed(move |_| load());
    save.on_click(move |_| {
        let a = crate::app();
        let idx = acc.selected_index() as usize;
        let Some(account) = a.config.accounts.get(idx) else { return };
        let field = |f: &anyui::TextField| String::from(crate::get_field_text(f).trim());
        let (f, u) = (field(&from), field(&to));
        // Dates have to be real dates, otherwise the responder would never switch.
        for d in [&f, &u] {
            if !d.is_empty() && crate::mail::rfc2822::epoch_secs(&format!("{} 00:00", d)).is_none() {
                anyui::MessageBox::show(
                    anyui::MessageBoxType::Warning,
                    t("Please enter dates as YYYY-MM-DD."),
                    Some("OK"),
                );
                return;
            }
        }
        let text = crate::get_field_text(&body);
        if on.get_state() != 0 && text.trim().is_empty() {
            anyui::MessageBox::show(anyui::MessageBoxType::Warning, t("Please enter a message."), Some("OK"));
            return;
        }
        extras::get().set_vacation(Vacation {
            account_id: account.id.clone(),
            enabled: on.get_state() != 0,
            from: f,
            to: u,
            subject: field(&subject),
            body: String::from(text.trim()),
        });
        extras::get().save();
        win.destroy();
    });
    cancel.on_click(move |_| win.destroy());
    win.on_close(|_| {});
}
