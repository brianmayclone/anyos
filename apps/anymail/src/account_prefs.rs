// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Per-account preferences: check interval, folder assignment, aliases,
//! Reply-To / Bcc defaults, reply position and notifications.

use anyos_std::{format, String};
use libanyui_client as anyui;
use libanyui_client::Widget;

use crate::storage::account::INTERVAL_NEVER;
use crate::ui::style::{self, Kind, Pill};

/// Interval choices in seconds. 0 = use the global setting.
const INTERVALS: [u32; 9] = [0, INTERVAL_NEVER, 60, 120, 300, 600, 900, 1800, 3600];

/// Local storage limit in MB (0 = unlimited).
const LIMITS_MB: [u32; 7] = [0, 100, 250, 500, 1024, 2048, 5120];
/// Age limit for stored bodies in days (0 = forever).
const KEEP_DAYS: [u32; 6] = [0, 30, 90, 180, 365, 730];

const W: u32 = 560;

/// The entries of a list in the user's language
fn choices(items: &str) -> String {
    let mut out = String::new();
    for item in items.split('|') {
        if !out.is_empty() {
            out.push('|');
        }
        out.push_str(anyos_std::i18n::t(item));
    }
    out
}

fn lbl(p: &anyui::View, text: &str, y: i32, color: u32) {
    let l = anyui::Label::new(text);
    l.set_position(20, y + 3);
    l.set_size(150, 20);
    l.set_text_color(color);
    p.add(&l);
}

fn field(p: &anyui::View, y: i32, text: &str, hint: &str) -> anyui::TextField {
    let f = anyui::TextField::new();
    f.set_position(176, y);
    f.set_size(W - 176 - 20, 26);
    f.set_text(text);
    f.set_placeholder(hint);
    p.add(&f);
    f
}

/// Open the preferences of account `idx`.
pub(crate) fn open(idx: usize) {
    let t = anyos_std::i18n::t;
    let colors = crate::tc();
    let a = crate::app();
    let Some(acc) = a.config.accounts.get(idx).cloned() else { return };

    let win = anyui::Window::new(&format!("{} - {}", t("Account preferences"), acc.label()), -1, -1, W, 720);
    win.set_color(colors.window_bg);
    win.set_modal(&a.win);
    win.set_min_size(W, 300);
    let foot = anyui::View::new();
    foot.set_dock(anyui::DOCK_BOTTOM);
    foot.set_size(W, 56);
    foot.set_color(colors.window_bg);
    win.add(&foot);
    let scroll = anyui::ScrollView::new();
    scroll.set_dock(anyui::DOCK_FILL);
    win.add(&scroll);
    let p = anyui::View::new();
    p.set_color(colors.window_bg);
    scroll.add(&p);

    let sec = colors.text_secondary;
    let mut y = 14;

    // ── Check interval ───────────────────────────────────────────────
    lbl(&p, t("Check for new mail"), y, sec);
    let iv = anyui::ComboBox::new();
    iv.set_position(176, y);
    iv.set_size(W - 176 - 20, 26);
    iv.set_items(&choices("Default (general setting)|Never|Every minute|Every 2 minutes|Every 5 minutes|Every 10 minutes|Every 15 minutes|Every 30 minutes|Every hour"));
    let sel = INTERVALS
        .iter()
        .position(|v| *v == acc.check_interval_secs)
        .unwrap_or(0);
    iv.set_selected_index(Some(sel as u32));
    p.add(&iv);
    y += 44;

    // ── Folders ──────────────────────────────────────────────────────
    let h = anyui::Label::new(t("Folders on the server"));
    h.set_position(20, y);
    h.set_size(W - 40, 20);
    h.set_font_size(14);
    h.set_text_color(colors.text);
    p.add(&h);
    y += 26;
    let hint = t("automatic");
    let sent = field(&p, y, &acc.folder_sent, hint);
    lbl(&p, t("Sent"), y, sec);
    y += 30;
    let drafts = field(&p, y, &acc.folder_drafts, hint);
    lbl(&p, t("Drafts"), y, sec);
    y += 30;
    let trash = field(&p, y, &acc.folder_trash, hint);
    lbl(&p, t("Trash"), y, sec);
    y += 30;
    let archive = field(&p, y, &acc.folder_archive, hint);
    lbl(&p, t("Archive"), y, sec);
    y += 30;
    let junk = field(&p, y, &acc.folder_junk, hint);
    lbl(&p, t("Junk"), y, sec);
    if !acc.is_imap() {
        for f in [&sent, &drafts, &trash, &archive, &junk] {
            f.set_enabled(false);
        }
    }
    y += 34;

    // ── Sending ──────────────────────────────────────────────────────
    let h = anyui::Label::new(t("Sending"));
    h.set_position(20, y);
    h.set_size(W - 40, 20);
    h.set_font_size(14);
    h.set_text_color(colors.text);
    p.add(&h);
    y += 26;
    lbl(&p, t("Reply-To"), y, sec);
    let reply_to = field(&p, y, &acc.reply_to, "name@example.com");
    y += 30;
    lbl(&p, t("Bcc to"), y, sec);
    let bcc = field(&p, y, &acc.auto_bcc, "name@example.com");
    y += 30;
    lbl(&p, t("Aliases"), y, sec);
    let ids = anyui::TextArea::new();
    ids.set_position(176, y);
    ids.set_size(W - 176 - 20, 64);
    ids.set_text(&acc.identities);
    p.add(&ids);
    y += 68;
    style::note(&p, t("One sender per line: Name <address>"), 176, y, W - 196);
    y += 26;
    let below = anyui::Checkbox::new(t("Reply below the quoted text"));
    below.set_position(20, y);
    below.set_size(W - 40, 22);
    below.set_state(acc.reply_below as u32);
    p.add(&below);
    y += 28;
    let notify = anyui::Checkbox::new(t("Desktop notification for new mail"));
    notify.set_position(20, y);
    notify.set_size(W - 40, 22);
    notify.set_state(acc.notify as u32);
    p.add(&notify);
    y += 38;

    // ── Offline ──────────────────────────────────────────────────────
    let h = anyui::Label::new(t("Offline and storage"));
    h.set_position(20, y);
    h.set_size(W - 40, 20);
    h.set_font_size(14);
    h.set_text_color(colors.text);
    p.add(&h);
    y += 26;
    let full = anyui::Checkbox::new(t("Sync everything in the background"));
    full.set_position(20, y);
    full.set_size(W - 40, 22);
    full.set_state(acc.full_sync as u32);
    p.add(&full);
    y += 22;
    style::note(&p, t("All folders: message headers first, then the contents, newest first."), 40, y, W - 60);
    y += 28;
    let headers = anyui::Checkbox::new(t("Download only message headers"));
    headers.set_position(20, y);
    headers.set_size(W - 40, 22);
    headers.set_state(acc.headers_only as u32);
    p.add(&headers);
    y += 30;
    lbl(&p, t("Local storage limit"), y, sec);
    let limit = anyui::ComboBox::new();
    limit.set_position(176, y);
    limit.set_size(W - 176 - 20, 26);
    limit.set_items(&choices("Unlimited|100 MB|250 MB|500 MB|1 GB|2 GB|5 GB"));
    limit.set_selected_index(Some(
        LIMITS_MB.iter().position(|v| *v == acc.max_local_mb).unwrap_or(0) as u32,
    ));
    p.add(&limit);
    y += 32;
    lbl(&p, t("Keep messages locally"), y, sec);
    let keep = anyui::ComboBox::new();
    keep.set_position(176, y);
    keep.set_size(W - 176 - 20, 26);
    keep.set_items(&choices("Forever|30 days|90 days|180 days|1 year|2 years"));
    keep.set_selected_index(Some(
        KEEP_DAYS.iter().position(|v| *v == acc.keep_days).unwrap_or(0) as u32,
    ));
    p.add(&keep);
    y += 32;
    style::note(&p, t("Removed bodies stay in the list and are downloaded again when you open the message."), 20, y, W - 40);
    y += 30;
    p.set_size(W - 16, y as u32);

    let save = Pill::new(&foot, (W - 236) as i32, 12, 100, 32, t("Save"), Kind::Primary);
    let cancel = Pill::new(&foot, (W - 128) as i32, 12, 108, 32, t("Cancel"), Kind::Secondary);

    save.on_click(move |_| {
        let a = crate::app();
        let Some(acc) = a.config.accounts.get_mut(idx) else { return };
        let txt = |f: &anyui::TextField| String::from(crate::get_field_text(f).trim());
        acc.check_interval_secs = INTERVALS[(iv.selected_index().unwrap_or(0) as usize).min(INTERVALS.len() - 1)];
        if acc.is_imap() {
            acc.folder_sent = txt(&sent);
            acc.folder_drafts = txt(&drafts);
            acc.folder_trash = txt(&trash);
            acc.folder_archive = txt(&archive);
            acc.folder_junk = txt(&junk);
        }
        acc.reply_to = txt(&reply_to);
        acc.auto_bcc = txt(&bcc);
        acc.identities = String::from(crate::get_field_text(&ids).trim());
        acc.reply_below = below.get_state() != 0;
        acc.notify = notify.get_state() != 0;
        acc.headers_only = headers.get_state() != 0;
        acc.full_sync = full.get_state() != 0;
        acc.max_local_mb = LIMITS_MB[(limit.selected_index().unwrap_or(0) as usize).min(LIMITS_MB.len() - 1)];
        acc.keep_days = KEEP_DAYS[(keep.selected_index().unwrap_or(0) as usize).min(KEEP_DAYS.len() - 1)];
        a.config.save();
        crate::enforce_storage_limits();
        crate::restart_check_timer();
        crate::populate_folder_tree();
        win.destroy();
    });
    cancel.on_click(move |_| win.destroy());
    win.on_close(|_| {});
}
