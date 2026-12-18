// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Messages outside the preview pane: tabs next to the mailbox, separate
//! message windows and the raw source viewer.
//!
//! Every opened message owns its parsed copy (`FullMessage`), so tabs and
//! windows stay valid when the list behind them changes.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libanyui_client as anyui;
use libanyui_client::Widget;

use crate::html_view;
use crate::mail::message::{ComposeMode, FullMessage};
use crate::ui::style;

/// Height of the header label inside a message view (see `ui::preview`).
const HEADER_H: u32 = 96;
/// Source view shows at most this many bytes.
const SOURCE_LIMIT: usize = 2 * 1024 * 1024;
const MAX_TAB_TITLE: usize = 26;

/// One opened message (tab page or window content).
struct Entry {
    key: u32,
    full: FullMessage,
    html_id: usize,
    /// Tab page (None for windows).
    page: Option<anyui::View>,
    /// Window (None for tabs).
    win: Option<anyui::Window>,
    title: String,
}

struct Host {
    tab_bar: anyui::TabBar,
    right: anyui::View,
    main_page: anyui::Control,
    /// Tab order: tab index = position + 1 (tab 0 is the mailbox).
    tabs: Vec<u32>,
}

static mut HOST: Option<Host> = None;
static mut ENTRIES: Vec<Box<Entry>> = Vec::new();
static mut NEXT_KEY: u32 = 1;

fn host() -> Option<&'static mut Host> {
    unsafe { (*core::ptr::addr_of_mut!(HOST)).as_mut() }
}

fn entries() -> &'static mut Vec<Box<Entry>> {
    unsafe { &mut *core::ptr::addr_of_mut!(ENTRIES) }
}

fn entry(key: u32) -> Option<&'static mut Entry> {
    entries().iter_mut().find(|e| e.key == key).map(|e| &mut **e)
}

/// Register the tab bar and the mailbox page. Call once after the layout
/// exists.
pub(crate) fn init(tab_bar: &anyui::TabBar, right: &anyui::View, main_page: &impl Widget) {
    let t = anyos_std::i18n::t;
    tab_bar.set_text(t("Mailbox"));
    tab_bar.set_visible(false);
    unsafe {
        *core::ptr::addr_of_mut!(HOST) = Some(Host {
            tab_bar: tab_bar.clone(),
            right: right.clone(),
            main_page: anyui::Control::from_id(main_page.id()),
            tabs: Vec::new(),
        });
    }
    tab_bar.on_active_changed(|e| show_tab(e.index as usize));
    tab_bar.on_tab_close(|e| {
        let idx = e.index as usize;
        if idx == 0 {
            // The mailbox itself cannot be closed.
            refresh_tab_bar(0);
        } else {
            close_tab_at(idx);
        }
    });
}

// ── Message text ────────────────────────────────────────────────────────────

/// Header block shown above the body.
pub(crate) fn header_text(full: &FullMessage) -> String {
    let t = anyos_std::i18n::t;
    let s = &full.summary;
    let mut h = format!(
        "{}: {}\n{}: {}\n",
        t("From"),
        s.from.to_header_string(),
        t("To"),
        crate::format_to_list(&s.to)
    );
    if !full.cc.is_empty() {
        h.push_str(&format!("{}: {}\n", t("Cc"), crate::format_to_list(&full.cc)));
    }
    h.push_str(&format!(
        "{}: {}\n{}: {}",
        t("Subject"),
        s.subject,
        t("Date"),
        crate::mail::rfc2822::format_date_short(&s.date)
    ));
    if !full.attachments.is_empty() {
        h.push_str(&format!(
            "\n{}: {} {}",
            t("Attachments"),
            full.attachments.len(),
            t("attachment(s)")
        ));
    }
    h
}

fn fill(html_id: usize, header: &anyui::Label, body: &anyui::TextEditor, full: &FullMessage) {
    header.set_text(&header_text(full));
    if !full.html_body.is_empty() {
        body.set_visible(false);
        html_view::show(html_id, &full.html_body, &full.attachments, &full.summary.from.address);
    } else {
        html_view::hide(html_id);
        body.set_visible(true);
        if !full.text_body.is_empty() {
            body.set_text(&full.text_body);
        } else {
            body.set_text(anyos_std::i18n::t("(No message body)"));
        }
    }
}

// ── Shared content (tab page / window) ──────────────────────────────────────

struct Content {
    root: anyui::View,
    html_id: usize,
    header: anyui::Label,
    body: anyui::TextEditor,
}

/// Action row (reply, forward, source...) plus header and body of one message.
fn build_content(key: u32, in_tab: bool, width: u32) -> Content {
    let t = anyos_std::i18n::t;
    let colors = crate::tc();
    let root = anyui::View::new();
    root.set_color(colors.window_bg);

    let bar = anyui::View::new();
    bar.set_dock(anyui::DOCK_TOP);
    bar.set_size(width, 40);
    bar.set_color(colors.window_bg);
    root.add(&bar);

    let mut x = 10;
    let mut add = |caption: &str, w: u32, mode: Option<ComposeMode>, action: u8| {
        let pill = style::Pill::new(&bar, x, 6, w, 28, caption, style::Kind::Secondary);
        pill.on_click(move |_| match (mode, action) {
            (Some(m), _) => {
                if let Some(e) = entry(key) {
                    crate::open_compose_from(m, &e.full);
                }
            }
            (None, 1) => {
                if let Some(e) = entry(key) {
                    open_source(&e.full);
                }
            }
            (None, 2) => {
                if let Some(e) = entry(key) {
                    let copy = crate::mail::mime::parse_message(&e.full.raw);
                    close_key(key);
                    open_window(copy);
                }
            }
            _ => {}
        });
        x += w as i32 + 8;
    };
    add(t("Reply"), 84, Some(ComposeMode::Reply), 0);
    add(t("Reply All"), 100, Some(ComposeMode::ReplyAll), 0);
    add(t("Forward"), 90, Some(ComposeMode::Forward), 0);
    add(t("View Source"), 110, None, 1);
    if in_tab {
        add(t("Open in Window"), 130, None, 2);
    }

    let (panel, header, body) = crate::ui::preview::build(
        colors.card_bg,
        colors.editor_bg,
        colors.text_secondary,
        colors.text,
    );
    panel.set_dock(anyui::DOCK_FILL);
    root.add(&panel);
    let html_id = html_view::init(&panel, HEADER_H);
    Content { root, html_id, header, body }
}

fn next_key() -> u32 {
    unsafe {
        let k = NEXT_KEY;
        NEXT_KEY += 1;
        k
    }
}

fn clip_title(subject: &str) -> String {
    let subject = subject.trim();
    let base = if subject.is_empty() { anyos_std::i18n::t("(No subject)") } else { subject };
    let mut out = String::new();
    for (n, c) in base.chars().enumerate() {
        if n >= MAX_TAB_TITLE {
            out.push_str("...");
            break;
        }
        // '|' separates tab labels.
        out.push(if c == '|' || c == '\n' || c == '\r' { ' ' } else { c });
    }
    out
}

// ── Tabs ────────────────────────────────────────────────────────────────────

/// Open `full` in a new tab and activate it.
pub(crate) fn open_tab(full: FullMessage) {
    let Some(h) = host() else { return };
    let key = next_key();
    let content = build_content(key, true, 800);
    content.root.set_dock(anyui::DOCK_FILL);
    content.root.set_visible(false);
    h.right.add(&content.root);
    fill(content.html_id, &content.header, &content.body, &full);
    let title = clip_title(&full.summary.subject);
    entries().push(Box::new(Entry {
        key,
        full,
        html_id: content.html_id,
        page: Some(content.root.clone()),
        win: None,
        title,
    }));
    h.tabs.push(key);
    let idx = h.tabs.len();
    refresh_tab_bar(idx);
    show_tab(idx);
}

/// Rebuild the tab labels and select `active`.
fn refresh_tab_bar(active: usize) {
    let Some(h) = host() else { return };
    let mut labels = String::from(anyos_std::i18n::t("Mailbox"));
    for key in &h.tabs {
        labels.push('|');
        if let Some(e) = entry(*key) {
            labels.push_str(&e.title);
        }
    }
    h.tab_bar.set_text(&labels);
    h.tab_bar.set_state(active as u32);
    h.tab_bar.set_visible(!h.tabs.is_empty());
}

/// Show page `idx` (0 = mailbox) and hide the others.
fn show_tab(idx: usize) {
    let Some(h) = host() else { return };
    h.main_page.set_visible(idx == 0);
    for (i, key) in h.tabs.iter().enumerate() {
        if let Some(page) = entry(*key).and_then(|e| e.page.as_ref()) {
            page.set_visible(i + 1 == idx);
        }
    }
}

fn close_tab_at(idx: usize) {
    let Some(h) = host() else { return };
    if idx == 0 || idx > h.tabs.len() {
        return;
    }
    let key = h.tabs.remove(idx - 1);
    destroy_entry(key);
    let next = idx.min(h.tabs.len());
    refresh_tab_bar(next);
    show_tab(next);
}

/// Close the active message tab (Ctrl+W). Returns true if one was closed.
pub(crate) fn close_active_tab() -> bool {
    let Some(h) = host() else { return false };
    let active = h.tab_bar.get_state() as usize;
    if active == 0 || active > h.tabs.len() {
        return false;
    }
    close_tab_at(active);
    true
}

/// Message of the active tab, if a message tab is in front.
pub(crate) fn active_full() -> Option<&'static FullMessage> {
    let h = host()?;
    let active = h.tab_bar.get_state() as usize;
    if active == 0 || active > h.tabs.len() {
        return None;
    }
    let key = h.tabs[active - 1];
    entry(key).map(|e| &e.full)
}

/// True while a message tab (not the mailbox) is in front.
pub(crate) fn tab_in_front() -> bool {
    active_full().is_some()
}

/// Step through the tabs (Ctrl+Tab); `delta` is +1 or -1.
pub(crate) fn cycle_tab(delta: i32) {
    let Some(h) = host() else { return };
    let count = h.tabs.len() as i32 + 1;
    if count <= 1 {
        return;
    }
    let active = h.tab_bar.get_state() as i32;
    let next = (active + delta).rem_euclid(count) as usize;
    h.tab_bar.set_state(next as u32);
    show_tab(next);
}

// ── Windows ─────────────────────────────────────────────────────────────────

/// Open `full` in its own window.
pub(crate) fn open_window(full: FullMessage) {
    let key = next_key();
    let title = clip_title(&full.summary.subject);
    let win = anyui::Window::new(&title, -1, -1, 900, 700);
    win.set_color(crate::tc().window_bg);
    let content = build_content(key, false, 900);
    content.root.set_dock(anyui::DOCK_FILL);
    win.add(&content.root);
    fill(content.html_id, &content.header, &content.body, &full);
    entries().push(Box::new(Entry {
        key,
        full,
        html_id: content.html_id,
        page: None,
        win: Some(win.clone()),
        title,
    }));
    win.on_close(move |_| destroy_entry(key));
    win.on_key_down(move |e| {
        if e.ctrl() && (e.char_code == b'w' as u32 || e.char_code == b'W' as u32) {
            close_key(key);
        }
    });
}

/// Close tab or window `key`.
fn close_key(key: u32) {
    if let Some(h) = host() {
        if let Some(pos) = h.tabs.iter().position(|k| *k == key) {
            close_tab_at(pos + 1);
            return;
        }
    }
    let win = entry(key).and_then(|e| e.win.clone());
    destroy_entry(key);
    if let Some(w) = win {
        w.destroy();
    }
}

fn destroy_entry(key: u32) {
    let Some(pos) = entries().iter().position(|e| e.key == key) else { return };
    let e = entries().remove(pos);
    html_view::destroy(e.html_id);
    if let Some(page) = e.page {
        page.remove();
    }
}

/// Close everything opened for messages (account removed, folder replaced).
pub(crate) fn close_all_tabs() {
    let Some(h) = host() else { return };
    let keys: Vec<u32> = h.tabs.drain(..).collect();
    for key in keys {
        destroy_entry(key);
    }
    refresh_tab_bar(0);
    show_tab(0);
}

// ── Source ──────────────────────────────────────────────────────────────────

/// Show the raw RFC 2822 source of `full` in a read-only window.
pub(crate) fn open_source(full: &FullMessage) {
    let t = anyos_std::i18n::t;
    let colors = crate::tc();
    let title = format!("{}: {}", t("Message Source"), clip_title(&full.summary.subject));
    let win = anyui::Window::new(&title, -1, -1, 920, 680);
    win.set_color(colors.window_bg);

    let bar = anyui::View::new();
    bar.set_dock(anyui::DOCK_BOTTOM);
    bar.set_size(920, 40);
    bar.set_color(colors.window_bg);
    win.add(&bar);

    let editor = anyui::TextEditor::new(920, 600);
    editor.set_dock(anyui::DOCK_FILL);
    editor.set_color(colors.editor_bg);
    editor.set_text_color(colors.text);
    editor.set_show_line_numbers(true);

    let raw = &full.raw;
    let shown = &raw[..raw.len().min(SOURCE_LIMIT)];
    let mut text = String::from_utf8_lossy(shown).into_owned();
    if shown.len() < raw.len() {
        text.push_str(&format!(
            "\n\n[{} {} / {} KB]",
            t("Source truncated at"),
            shown.len() / 1024,
            raw.len() / 1024
        ));
    }
    editor.set_text(&text);
    editor.set_read_only(true);

    let size = format!("{} {}", crate::mail::rfc2822::format_size(raw.len() as u64), t("total"));
    let info = anyui::Label::new(&size);
    info.set_position(380, 12);
    info.set_size(520, 20);
    info.set_text_color(colors.text_secondary);
    bar.add(&info);

    let copy = style::Pill::new(&bar, 10, 6, 110, 28, t("Copy All"), style::Kind::Secondary);
    let ed = editor.clone();
    copy.on_click(move |_| {
        ed.select_all();
        ed.copy();
    });
    let save = style::Pill::new(&bar, 128, 6, 110, 28, t("Save as .eml"), style::Kind::Secondary);
    let data = full.raw.clone();
    save.on_click(move |_| {
        if let Some(path) = anyui::FileDialog::save_file("message.eml") {
            let _ = anyos_std::fs::write_bytes(&path, &data);
        }
    });
    let close = style::Pill::new(&bar, 246, 6, 100, 28, t("Close"), style::Kind::Secondary);
    let w = win.clone();
    close.on_click(move |_| w.destroy());
    win.add(&editor);
}
