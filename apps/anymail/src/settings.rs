// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Settings window in the App Store look: sidebar navigation, large titles,
//! rounded cards and pill buttons.

use anyos_std::{format, String};
use libanyui_client as anyui;
use libanyui_client::Widget;

use crate::ui::style::{self, Kind, Pill};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Page {
    Accounts = 0,
    Filters = 1,
    LocalStorage = 2,
    General = 3,
    Log = 4,
    Delivery = 5,
}

const SIDE: u32 = 200;

/// Choices of the auto-check combo box, in minutes (0 = never).
const INTERVALS: [u32; 8] = [0, 1, 2, 5, 10, 15, 30, 60];

/// A page beside the side bar. It scrolls when the window is lower than `height`.
fn page_view(win: &anyui::Window, height: u32) -> (anyui::ScrollView, anyui::View) {
    let scroll = anyui::ScrollView::new();
    scroll.set_dock(anyui::DOCK_FILL);
    scroll.set_color(crate::tc().window_bg);
    win.add(&scroll);
    let v = anyui::View::new();
    v.set_size(600, height);
    v.set_color(crate::tc().window_bg);
    scroll.add(&v);
    (scroll, v)
}

fn account_type(a: &crate::storage::account::Account) -> &'static str {
    let t = anyos_std::i18n::t;
    if a.system_id.is_some() {
        t("Internet Accounts")
    } else if a.is_local() {
        t("Local storage")
    } else if a.is_exchange() {
        crate::protocol::exchange::label(a)
    } else if a.is_pop3() {
        "POP3"
    } else if a.is_oauth() {
        "IMAP (OAuth)"
    } else {
        "IMAP"
    }
}

fn fill_accounts(grid: &anyui::DataGrid) {
    let accounts = &crate::app().config.accounts;
    grid.set_row_count(accounts.len() as u32);
    for (i, a) in accounts.iter().enumerate() {
        let r = i as u32;
        grid.set_cell(r, 0, a.label());
        grid.set_cell(r, 1, account_type(a));
        grid.set_cell(r, 2, if a.is_local() { "-" } else { &a.email });
    }
}

fn filter_summary() -> String {
    let t = anyos_std::i18n::t;
    let rules = crate::rules::store::load(&crate::app().base_dir);
    let on = rules.iter().filter(|r| r.enabled).count();
    format!("{}: {} ({} {})", t("Rules"), rules.len(), on, t("enabled"))
}

pub(crate) fn open(start: Page) {
    let t = anyos_std::i18n::t;
    let colors = crate::tc();
    let win = anyui::Window::new(t("Settings"), -1, -1, 820, 560);
    win.set_color(colors.window_bg);
    win.set_min_size(820, 360);

    style::side_surface(&win, SIDE);

    // ── Accounts ──────────────────────────────────────────────────────
    let (s_acc, p_acc) = page_view(&win, 534);
    style::title(&p_acc, t("Mail accounts"), 24, 20, 500);
    style::card(&p_acc, 24, 60, 572, 300);
    let grid = anyui::DataGrid::new(556, 284);
    grid.set_position(32, 68);
    grid.set_columns(&[
        anyui::ColumnDef::new(t("Name")).width(190),
        anyui::ColumnDef::new(t("Type")).width(120),
        anyui::ColumnDef::new(t("Email")).width(240),
    ]);
    grid.set_row_height(30);
    grid.set_header_height(26);
    grid.set_color(colors.card_bg);
    grid.set_text_color(colors.text);
    p_acc.add(&grid);
    let b_add = Pill::new(&p_acc, 24, 376, 150, 32, t("Add account..."), Kind::Primary);
    let b_local = Pill::new(&p_acc, 182, 376, 190, 32, t("New local account..."), Kind::Secondary);
    let b_edit = Pill::new(&p_acc, 380, 376, 100, 32, t("Edit..."), Kind::Secondary);
    let b_rem = Pill::new(&p_acc, 488, 376, 108, 32, t("Remove"), Kind::Danger);
    let b_prefs = Pill::new(&p_acc, 24, 416, 240, 32, t("Account preferences..."), Kind::Secondary);
    style::note(&p_acc, t("Folders, aliases, Reply-To, Bcc, check interval and notifications per account."), 24, 456, 572);
    style::note(&p_acc, t("A local account only stores mail on this computer. It never connects to a server."), 24, 478, 572);
    style::note(&p_acc, t("Tip: use a local account as storage that filters can move or copy mail into."), 24, 500, 572);

    // ── Filters ───────────────────────────────────────────────────────
    let (s_fil, p_fil) = page_view(&win, 290);
    style::title(&p_fil, t("Filters"), 24, 20, 500);
    style::card(&p_fil, 24, 60, 572, 120);
    let fil_info = style::heading(&p_fil, &filter_summary(), 44, 76, 520);
    style::note(&p_fil, t("Filters sort incoming mail: move, copy, tag, mark or redirect it, based on conditions."), 44, 104, 540);
    style::note(&p_fil, t("They run automatically after every mail check."), 44, 126, 540);
    let b_manage = Pill::new(&p_fil, 24, 200, 180, 32, t("Manage filters..."), Kind::Primary);
    let b_run = Pill::new(&p_fil, 212, 200, 160, 32, t("Run filters now"), Kind::Secondary);
    let b_log = Pill::new(&p_fil, 380, 200, 216, 32, t("Filter log and undo..."), Kind::Secondary);
    style::note(&p_fil, t("Tip: right-click a message and choose \"Create Filter from Message...\"."), 24, 252, 572);

    // ── Local storage ─────────────────────────────────────────────────
    let (s_loc, p_loc) = page_view(&win, 230);
    style::title(&p_loc, t("Local Storage"), 24, 20, 500);
    style::card(&p_loc, 24, 60, 572, 100);
    style::note(&p_loc, t("A local account only stores mail on this computer. It never connects to a server."), 44, 78, 540);
    style::note(&p_loc, t("Create one here, add your own folders, then pick it as target in a filter."), 44, 102, 540);
    style::note(&p_loc, t("A local account becomes an IMAP account only when you convert it (Accounts > Edit)."), 44, 126, 540);
    let b_loc_new = Pill::new(&p_loc, 24, 180, 280, 32, t("New local account or folder..."), Kind::Primary);

    // ── General ───────────────────────────────────────────────────────
    let (s_gen, p_gen) = page_view(&win, 510);
    style::title(&p_gen, t("General"), 24, 20, 500);
    style::card(&p_gen, 24, 60, 572, 110);
    let chk = anyui::Checkbox::new(t("Check mail on startup"));
    chk.set_position(44, 84);
    chk.set_size(400, 22);
    chk.set_state(crate::app().config.check_on_startup as u32);
    p_gen.add(&chk);
    let iv_label = anyui::Label::new(&format!("{}:", t("Check for new mail")));
    iv_label.set_position(44, 124);
    iv_label.set_size(180, 22);
    iv_label.set_text_color(colors.text_secondary);
    p_gen.add(&iv_label);
    let iv_combo = anyui::ComboBox::new();
    iv_combo.set_position(230, 120);
    iv_combo.set_size(220, 26);
    iv_combo.set_items(&anyos_std::i18n::t_items(
        "Never|Every minute|Every 2 minutes|Every 5 minutes|Every 10 minutes|Every 15 minutes|Every 30 minutes|Every hour",
    ));
    let cur = crate::app().config.check_interval_minutes;
    let sel = INTERVALS.iter().position(|m| *m == cur).unwrap_or(3);
    iv_combo.set_selected_index(Some(sel as u32));
    p_gen.add(&iv_combo);

    // Notifications and privacy
    style::card(&p_gen, 24, 190, 572, 150);
    let notify_chk = anyui::Checkbox::new(t("Desktop notification for new mail"));
    notify_chk.set_position(44, 208);
    notify_chk.set_size(500, 22);
    notify_chk.set_state(crate::app().config.notify_new_mail as u32);
    p_gen.add(&notify_chk);
    let img_label = anyui::Label::new(&format!("{}:", t("Remote images")));
    img_label.set_position(44, 248);
    img_label.set_size(180, 22);
    img_label.set_text_color(colors.text_secondary);
    p_gen.add(&img_label);
    let img_combo = anyui::ComboBox::new();
    img_combo.set_position(230, 244);
    img_combo.set_size(220, 26);
    img_combo.set_items(&anyos_std::i18n::t_items("Ask each time|Always load|Never load"));
    img_combo.set_selected_index(Some(crate::app().config.remote_images.min(2)));
    p_gen.add(&img_combo);
    style::note(&p_gen, t("Remote images can tell the sender that you read the mail."), 44, 282, 540);
    let senders_count = crate::app().config.image_senders.lines().filter(|l| !l.trim().is_empty()).count();
    let senders_info = style::note(&p_gen, &format!("{}: {}", t("Trusted senders"), senders_count), 44, 306, 380);
    let b_senders = Pill::new(&p_gen, 436, 300, 148, 30, t("Clear list"), Kind::Secondary);
    style::card(&p_gen, 24, 356, 572, 84);
    let fetch_chk = anyui::Checkbox::new(t("Filters download missing message bodies"));
    fetch_chk.set_position(44, 370);
    fetch_chk.set_size(540, 22);
    fetch_chk.set_state(crate::app().config.filter_fetch_bodies as u32);
    p_gen.add(&fetch_chk);
    style::note(&p_gen, t("Applies to filters that look into the message text (headers-only accounts, removed bodies)."), 44, 400, 540);
    let categories = anyui::Checkbox::new(t("Inbox Categories"));
    categories.set_position(214, 464);
    categories.set_size(370, 24);
    categories.set_state(crate::app().filters.categories as u32);
    categories.on_checked_changed(|e| crate::ui::filters::change_categories(e.checked));
    p_gen.add(&categories);
    let b_contacts = Pill::new(&p_gen, 24, 460, 170, 32, t("Address book..."), Kind::Secondary);

    // ── Log ───────────────────────────────────────────────────────────
    let (s_log, p_log) = page_view(&win, 280);
    style::title(&p_log, t("Log"), 24, 20, 500);
    style::card(&p_log, 24, 60, 572, 150);
    style::note(&p_log, t("The log shows connections, errors and sync steps of all accounts."), 44, 78, 540);
    let trace_chk = anyui::Checkbox::new(t("Log communication with the mail server"));
    trace_chk.set_position(44, 108);
    trace_chk.set_size(520, 22);
    trace_chk.set_state(crate::applog::trace_on() as u32);
    p_log.add(&trace_chk);
    style::note(&p_log, t("Shows every IMAP and SMTP command and the reply. Passwords are never logged."), 44, 138, 540);
    style::note(&p_log, t("Tip: open the log after \"Get Mail\" to see why a mailbox stays empty."), 44, 162, 540);
    let b_openlog = Pill::new(&p_log, 24, 230, 190, 32, t("Open log viewer..."), Kind::Primary);
    let b_clearlog = Pill::new(&p_log, 222, 230, 130, 32, t("Clear log"), Kind::Secondary);

    // ── Sending and absence ───────────────────────────────────────────
    let (s_del, p_del) = page_view(&win, 392);
    style::title(&p_del, t("Sending and absence"), 24, 20, 500);
    style::card(&p_del, 24, 60, 572, 120);
    let undo_label = anyui::Label::new(&format!("{}:", t("Undo send")));
    undo_label.set_position(44, 84);
    undo_label.set_size(180, 22);
    undo_label.set_text_color(colors.text_secondary);
    p_del.add(&undo_label);
    let undo_combo = anyui::ComboBox::new();
    undo_combo.set_position(230, 80);
    undo_combo.set_size(220, 26);
    undo_combo.set_items(&anyos_std::i18n::t_items("Off|5 seconds|10 seconds|20 seconds|30 seconds"));
    let cur = crate::extras::get().undo_secs;
    undo_combo.set_selected_index(Some(
        crate::extras::UNDO_CHOICES.iter().position(|v| *v == cur).unwrap_or(2) as u32,
    ));
    p_del.add(&undo_combo);
    style::note(&p_del, t("A sent message is held back for this time, so you can still take it back."), 44, 118, 540);
    style::note(&p_del, t("In the compose window, \"Send later\" sends at a time you choose."), 44, 142, 540);
    style::card(&p_del, 24, 200, 572, 176);
    let b_pending = Pill::new(&p_del, 44, 220, 280, 32, t("Outbox and snoozed messages..."), Kind::Secondary);
    let b_vac = Pill::new(&p_del, 44, 260, 280, 32, t("Out of office..."), Kind::Secondary);
    let b_keys = Pill::new(&p_del, 44, 300, 280, 32, t("Keys and certificates..."), Kind::Secondary);
    style::note(&p_del, t("Snooze: right-click a message and choose \"Snooze...\"."), 44, 342, 540);

    let pages = [s_acc, s_fil, s_loc, s_gen, s_log, s_del];
    let show = move |page: usize| {
        for (i, p) in pages.iter().enumerate() {
            p.set_visible(i == page);
        }
    };
    let nav_cell: alloc::rc::Rc<core::cell::RefCell<Option<style::Nav>>> =
        alloc::rc::Rc::new(core::cell::RefCell::new(None));
    let nav = style::Nav::new(
        &win,
        10,
        24,
        SIDE - 20,
        &[
            ("mail", t("Accounts")),
            ("filter", t("Filters")),
            ("database", t("Local Storage")),
            ("settings", t("General")),
            ("file-text", t("Log")),
            ("clock", t("Sending")),
        ],
        {
            let show = show.clone();
            let nav_cell = nav_cell.clone();
            move |i| {
                show(i);
                if let Some(n) = nav_cell.borrow().as_ref() {
                    n.select(i);
                }
            }
        },
    );
    // The click callback needs the Nav itself to move the highlight.
    *nav_cell.borrow_mut() = Some(nav.clone());
    nav.select(start as usize);
    show(start as usize);
    let _ = show;

    fill_accounts(&grid);
    win.on_focus(move |_| {
        fill_accounts(&grid);
        fil_info.set_text(&filter_summary());
    });

    b_add.on_click(|_| crate::open_account_add());
    b_local.on_click(|_| crate::open_local_storage());
    b_loc_new.on_click(|_| crate::open_local_storage());
    b_edit.on_click(move |_| {
        let row = grid.selected_row() as usize;
        let a = crate::app();
        if row < a.config.accounts.len() {
            a.current_account = row;
            a.config.active_account = row;
            crate::open_account_setup(false);
        }
    });
    b_rem.on_click(move |_| {
        let row = grid.selected_row() as usize;
        let a = crate::app();
        if row < a.config.accounts.len() {
            a.current_account = row;
            crate::confirm_remove_account();
        }
    });
    b_pending.on_click(|_| crate::delivery::open_pending());
    b_keys.on_click(|_| crate::keys_win::open());
    b_vac.on_click(|_| crate::delivery::open_vacation(crate::app().current_account));
    undo_combo.on_selection_changed(|e| {
        let x = crate::extras::get();
        let idx = (e.index as usize).min(crate::extras::UNDO_CHOICES.len() - 1);
        x.undo_secs = crate::extras::UNDO_CHOICES[idx];
        x.save();
    });
    b_openlog.on_click(|_| crate::ui::logview::open());
    b_clearlog.on_click(|_| crate::applog::clear());
    trace_chk.on_checked_changed(|e| crate::applog::set_trace(e.checked));
    b_manage.on_click(|_| crate::rules::dialog::open());
    b_run.on_click(|_| crate::run_filters_now());
    b_log.on_click(|_| crate::rules::review::open_log());
    b_contacts.on_click(|_| crate::open_contacts());
    b_prefs.on_click(move |_| {
        let row = grid.selected_row() as usize;
        if row < crate::app().config.accounts.len() {
            crate::account_prefs::open(row);
        }
    });
    fetch_chk.on_checked_changed(|e| {
        let a = crate::app();
        a.config.filter_fetch_bodies = e.checked;
        a.config.save();
    });
    notify_chk.on_checked_changed(|e| {
        let a = crate::app();
        a.config.notify_new_mail = e.checked;
        a.config.save();
    });
    img_combo.on_selection_changed(|e| {
        let a = crate::app();
        a.config.remote_images = e.index.min(2);
        a.config.save();
    });
    b_senders.on_click(move |_| {
        let a = crate::app();
        a.config.image_senders.clear();
        a.config.save();
        senders_info.set_text(&format!("{}: 0", anyos_std::i18n::t("Trusted senders")));
    });
    iv_combo.on_selection_changed(|e| {
        let a = crate::app();
        let idx = (e.index as usize).min(INTERVALS.len() - 1);
        a.config.check_interval_minutes = INTERVALS[idx];
        a.config.save();
        crate::restart_check_timer();
    });
    chk.on_checked_changed(|e| {
        let a = crate::app();
        a.config.check_on_startup = e.checked;
        a.config.save();
    });
    win.on_close(|_| {});
}
