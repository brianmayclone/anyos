// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! The message pane used by the preview, the message tabs and message
//! windows: header card (avatar, subject, clickable addresses, date with
//! zone), attachment list with open / save / save all / ZIP, and the body
//! (rendered HTML or selectable text).
//!
//! Addresses are links: a click starts a new message to that address
//! (`mailto`), the context menu copies it. Rendered HTML can be selected
//! with the mouse (drag, double/triple click, Ctrl+A, Ctrl+C); "Text view" shows the
//! message as plain text in an editor as an alternative.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libanyui_client as anyui;
use libanyui_client::Widget;

use super::attachment_names::unique_name;
use crate::html_view;
use crate::mail::ical::{self, Answer, Invite};
use crate::mail::message::{Attachment, FullMessage};
use crate::unsub::Targets;
use crate::mail::rfc2822::EmailAddress;
use crate::ui::style;

const ATT_PANEL_H: u32 = 120;
const ATT_GRID_Y: u32 = 34;
// Include the horizontal scrollbar below two rows in a narrow pane.
const ATT_GRID_H: u32 = ATT_PANEL_H - ATT_GRID_Y;
/// Height of the collapsed strip: title row plus one row of tiles.
const ATT_STRIP_H: u32 = 72;
const ATT_ROW_H: u32 = 36;
const ATT_LIST_MIN_H: u32 = 430;

/// The header and the footer must reserve the same space for attachments.
fn attachment_height(height: u32) -> u32 {
    if height < ATT_STRIP_H + 58 + 54 {
        ATT_ROW_H
    } else if height >= ATT_LIST_MIN_H && expanded() {
        ATT_PANEL_H
    } else {
        ATT_STRIP_H
    }
}

/// Attachment panel expanded (list) or collapsed (tiles); shared by all panes.
static mut ATT_EXPANDED: bool = false;

struct HeaderLayout {
    avatar: anyui::ImageView,
    initial: anyui::Label,
    subject: anyui::Label,
    actions: Option<anyui::IconButton>,
}

struct Pane {
    panel: anyui::View,
    hdr: anyui::View,
    header_scroll: anyui::ScrollView,
    last_size: (u32, u32),
    /// Controls of the current header contents (removed on the next `show`).
    hdr_items: Vec<anyui::Control>,
    header_layout: Option<HeaderLayout>,
    body: anyui::TextEditor,
    att: anyui::View,
    att_grid: anyui::DataGrid,
    att_title: anyui::Label,
    tiles: Vec<anyui::Control>,
    file_choices: anyui::ContextMenu,
    // Copy of what is shown.
    raw: Vec<u8>,
    subject: String,
    html: String,
    text: String,
    attachments: Vec<Attachment>,
    sender: String,
    plain_mode: bool,
    shown: bool,
    att_menu: Option<anyui::IconButton>,
    /// Calendar invitation of the message (banner with Accept / Decline).
    invite: Option<Invite>,
    /// Signature / encryption notes of the message.
    security: Vec<crate::mail::message::SecurityNote>,
    /// Newsletter unsubscribe targets.
    unsub: Targets,
    from_addr: EmailAddress,
    to_all: Vec<EmailAddress>,
    cc_all: Vec<EmailAddress>,
}

static mut PANES: Vec<Option<Box<Pane>>> = Vec::new();

fn panes() -> &'static mut Vec<Option<Box<Pane>>> {
    unsafe { &mut *core::ptr::addr_of_mut!(PANES) }
}

fn pane(id: usize) -> Option<&'static mut Pane> {
    panes().get_mut(id).and_then(|p| p.as_deref_mut())
}

/// Build a pane. Returns the container and the pane id (also the id of its
/// HTML view).
pub(crate) fn build() -> (anyui::View, usize) {
    let t = anyos_std::i18n::t;
    let colors = crate::tc();
    let panel = anyui::View::new();

    let hdr = anyui::View::new();
    let header_scroll = anyui::ScrollView::new();
    header_scroll.set_dock(anyui::DOCK_TOP);
    header_scroll.set_size(800, 96);
    header_scroll.set_color(colors.card_bg);
    hdr.set_size(800, 96);
    hdr.set_color(colors.card_bg);
    header_scroll.add(&hdr);
    panel.add(&header_scroll);

    // Attachment strip at the bottom (only shown when the message has some).
    let att = anyui::View::new();
    att.set_dock(anyui::DOCK_BOTTOM);
    att.set_size(800, ATT_PANEL_H);
    att.set_color(colors.card_bg);
    panel.add(&att);
    att.set_visible(false);

    let att_title = style::text("", 14, 8, 162, 13, colors.text, true);
    att.add(&att_title);
    let grid = anyui::DataGrid::new(780, ATT_GRID_H);
    grid.set_position(10, ATT_GRID_Y as i32);
    grid.set_columns(&[
        anyui::ColumnDef::new(t("Attachment")).width(80).fill(),
        anyui::ColumnDef::new(t("Type")).width(88),
        anyui::ColumnDef::new(t("Size")).width(72).align(anyui::ALIGN_RIGHT),
    ]);
    grid.set_selection_mode(anyui::SELECTION_MULTI);
    grid.set_row_height(24);
    grid.set_header_height(22);
    grid.set_color(colors.editor_bg);
    grid.set_text_color(colors.text);
    att.add(&grid);

    let body = anyui::TextEditor::new(800, 350);
    body.set_dock(anyui::DOCK_FILL);
    body.set_color(colors.editor_bg);
    body.set_text_color(colors.text);
    body.set_show_line_numbers(false);
    // A message to read has no marked line: a colour without opacity.
    body.set_palette([0, 0, 0, 1, 0]);
    body.set_read_only(true);
    panel.add(&body);

    let id = html_view::init(&panel, 96);
    while panes().len() <= id {
        panes().push(None);
    }
    let p = Box::new(Pane {
        panel: panel.clone(),
        hdr,
        header_scroll,
        last_size: (0, 0),
        hdr_items: Vec::new(),
        header_layout: None,
        body,
        att,
        att_grid: grid.clone(),
        att_title,
        tiles: Vec::new(),
        file_choices: anyui::ContextMenu::new(""),
        raw: Vec::new(),
        subject: String::new(),
        html: String::new(),
        text: String::new(),
        attachments: Vec::new(),
        sender: String::new(),
        plain_mode: false,
        shown: false,
        att_menu: None,
        invite: None,
        security: Vec::new(),
        unsub: Targets::default(),
        from_addr: EmailAddress::new(""),
        to_all: Vec::new(),
        cc_all: Vec::new(),
    });
    panes()[id] = Some(p);
    grid.on_submit(move |_| attachment_action(id, AttAction::Open));
    if let Some(p) = pane(id) {
        p.att_title.set_context_menu(&p.file_choices);
        p.file_choices.on_item_click(move |e| toggle_tile(id, e.index as usize));
        p.att_title.on_click(move |_| toggle_att(id));
    }
    (panel, id)
}

/// Keep the subject and actions in view. Short panes scroll the remaining
/// address rows independently so even the stacked layout has room for text.
fn fit_header(id: usize, p: &mut Pane) {
    let (width, height) = p.panel.get_size();
    if width < 100 || height == 0 { return; }
    p.last_size = (width, height);
    let full = p.hdr.get_size().1;
    let footer = if p.attachments.is_empty() { 0 } else { attachment_height(height) };
    let available = height.saturating_sub(footer);
    let visible = if available >= full + 84 { full }
        else if available < 106 { full.min(32) }
        else { full.min(58) };
    // Leave room for the vertical scrollbar without creating a horizontal one.
    let inner = width.saturating_sub(if visible < full { 16 } else { 0 });
    p.hdr.set_size(inner, full);
    p.header_scroll.set_size(width, visible);
    html_view::set_header_height(id, visible);
    if let Some(header) = &p.header_layout {
        let compact = visible < 58;
        let (x, y, side, left) = if compact { (12, 3, 26, 48) } else { (16, 12, 40, 70) };
        header.avatar.set_position(x, y);
        header.avatar.set_size(side, side);
        header.initial.set_position(x, y);
        header.initial.set_size(side, side);
        header.subject.set_position(left, if compact { 3 } else { 10 });
        let right = if header.actions.is_some() { 55 } else { 20 };
        header.subject.set_size(inner.saturating_sub(left as u32 + right), 26);
        if let Some(button) = &header.actions {
            button.set_position(inner.saturating_sub(44) as i32, if compact { 1 } else { 7 });
        }
    }
}

pub(crate) fn resize() {
    for id in 0..panes().len() {
        let Some(p) = pane(id) else { continue };
        if !p.shown || p.last_size == p.panel.get_size() { continue; }
        fit_header(id, p);
        if !p.attachments.is_empty() { update_att_layout(id); }
    }
}

pub(crate) fn destroy(id: usize) {
    html_view::destroy(id);
    if let Some(slot) = panes().get_mut(id) {
        *slot = None;
    }
}

/// Font size of the text view.
pub(crate) fn set_font_size(id: usize, size: u32) {
    if let Some(p) = pane(id) {
        p.body.set_font_size(size);
    }
}

/// Empty pane (no message selected).
pub(crate) fn clear(id: usize) {
    let Some(p) = pane(id) else { return };
    p.header_layout = None;
    for c in p.hdr_items.drain(..) {
        c.remove();
    }
    p.hdr.set_size(800, 0);
    p.header_scroll.set_size(800, 0);
    p.att.set_visible(false);
    html_view::set_footer_height(id, 0);
    p.shown = false;
    p.raw.clear();
    html_view::hide(id);
    p.body.set_visible(true);
    p.body.set_text("");
}

/// Show only the body text (message not downloaded yet).
pub(crate) fn show_preview_text(id: usize, from: &EmailAddress, subject: &str, date: &str, to: &[EmailAddress], text: &str) {
    let Some(p) = pane(id) else { return };
    p.raw.clear();
    p.attachments.clear();
    p.invite = None;
    p.security.clear();
    p.unsub = Targets::default();
    p.subject = String::from(subject);
    p.html.clear();
    p.text = String::from(text);
    p.shown = true;
    p.plain_mode = false;
    build_header(id, from, to, &[], subject, date, false);
    set_attachments(id);
    html_view::hide(id);
    let p = pane(id).unwrap();
    p.body.set_visible(true);
    p.body.set_text(text);
}

/// Show a full message.
pub(crate) fn show(id: usize, full: &FullMessage) {
    let Some(p) = pane(id) else { return };
    p.raw = full.raw.clone();
    p.subject = full.summary.subject.clone();
    p.html = full.html_body.clone();
    p.text = full.text_body.clone();
    p.attachments = full.attachments.clone();
    p.sender = full.summary.from.address.clone();
    p.shown = true;
    p.plain_mode = false;
    p.security = full.security.clone();
    p.invite = if full.calendar.is_empty() { None } else { ical::parse(&full.calendar) };
    p.unsub = crate::unsub::parse(&full.list_unsubscribe, &full.list_unsubscribe_post);
    p.from_addr = full.summary.from.clone();
    p.to_all = full.summary.to.clone();
    p.cc_all = full.cc.clone();
    build_header(
        id,
        &full.summary.from,
        &full.summary.to,
        &full.cc,
        &full.summary.subject,
        &full.summary.date,
        true,
    );
    set_attachments(id);
    show_body(id);
}

fn show_body(id: usize) {
    let Some(p) = pane(id) else { return };
    let page = if p.plain_mode {
        None
    } else if p.html.is_empty() {
        crate::text_page::from_text(&p.text)
    } else {
        Some(p.html.clone())
    };
    if let Some(html) = page {
        p.body.set_visible(false);
        let atts = p.attachments.clone();
        let sender = p.sender.clone();
        html_view::show(id, &html, &atts, &sender);
    } else {
        html_view::hide(id);
        p.body.set_visible(true);
        let text = if p.plain_mode && !p.html.is_empty() && p.text.trim().is_empty() {
            html_to_text(&p.html)
        } else if p.text.trim().is_empty() && !p.html.is_empty() {
            html_to_text(&p.html)
        } else {
            p.text.clone()
        };
        if text.trim().is_empty() {
            p.body.set_text(anyos_std::i18n::t("(No message body)"));
        } else {
            p.body.set_text(&text);
        }
    }
}

fn toggle_plain(id: usize) {
    let Some(p) = pane(id) else { return };
    if p.html.is_empty() && p.text.trim().is_empty() {
        return;
    }
    p.plain_mode = !p.plain_mode;
    show_body(id);
    let (from_text, plain) = (p.shown, p.plain_mode);
    if from_text {
        crate::set_status(if plain {
            anyos_std::i18n::t("Text view: select text with the mouse, Ctrl+C copies it.")
        } else {
            anyos_std::i18n::t("HTML view")
        });
    }
}

/// The text of the message (for copying).
fn message_text(id: usize) -> String {
    let Some(p) = pane(id) else { return String::new() };
    if p.text.trim().is_empty() && !p.html.is_empty() {
        html_to_text(&p.html)
    } else {
        p.text.clone()
    }
}

// ── Header ──────────────────────────────────────────────────────────────────

fn initial(addr: &EmailAddress) -> String {
    let src = if addr.name.is_empty() { addr.address.as_str() } else { addr.name.as_str() };
    src.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| String::from("?"))
}

fn avatar_color(addr: &EmailAddress) -> u32 {
    const PALETTE: [u32; 6] = [0xff0a84ff, 0xff30b0c7, 0xff34c759, 0xffff9f0a, 0xffbf5af2, 0xffff453a];
    let h = addr.address.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    PALETTE[(h % PALETTE.len() as u32) as usize]
}

/// An address as clickable link: click = new message, right click = menu.
fn address_link(addr: &EmailAddress, x: i32, y: i32, size: u32) -> (anyui::LinkLabel, u32) {
    let t = anyos_std::i18n::t;
    let label = if addr.name.is_empty() { addr.address.clone() } else { addr.name.clone() };
    let (w, _) = anyui::measure_text(&label, 0, size as u16);
    let link = anyui::LinkLabel::new(&label);
    link.set_position(x, y);
    link.set_size(w + 6, size + 8);
    link.set_font_size(size);
    link.set_tooltip(&format!("mailto:{}", addr.address));
    let a = addr.address.clone();
    link.on_click(move |_| write_to(&a));
    let menu = anyui::ContextMenu::new(&format!("@edit\x1f{}|{}", t("Write Mail"), t("Copy Address")));
    let a = addr.address.clone();
    menu.on_item_click(move |e| match e.index {
        0 => write_to(&a),
        1 => anyui::clipboard_set(&a),
        _ => {}
    });
    link.set_context_menu(&menu);
    (link, w + 6)
}

fn write_to(address: &str) {
    let m = crate::link::Mailto { to: String::from(address), ..Default::default() };
    crate::open_compose_with(crate::ComposeMode::New, Some(m));
}

fn build_header(
    id: usize,
    from: &EmailAddress,
    to: &[EmailAddress],
    cc: &[EmailAddress],
    subject: &str,
    date: &str,
    with_actions: bool,
) {
    let Some(p) = pane(id) else { return };
    let t = anyos_std::i18n::t;
    let colors = crate::tc();
    p.header_layout = None;
    for c in p.hdr_items.drain(..) {
        c.remove();
    }
    let (pw, _) = p.panel.get_size();
    let width = if pw < 300 { 800 } else { pw };
    let left = 70;
    let avail = width.saturating_sub(left as u32 + 20);
    let mut items: Vec<anyui::Control> = Vec::new();
    let mut y = 10;

    // Avatar
    let av = style::rounded(40, 40, 20, avatar_color(from));
    av.set_position(16, 12);
    p.hdr.add(&av);
    items.push(anyui::Control::from_id(av.id()));
    let ini = style::text(&initial(from), 16, 12, 40, 16, 0xffffffff, true);
    ini.set_size(40, 40);
    ini.set_text_align(anyui::TEXT_ALIGN_CENTER);
    p.hdr.add(&ini);
    items.push(anyui::Control::from_id(ini.id()));

    // Subject
    let subj = if subject.trim().is_empty() { t("(No subject)") } else { subject };
    let act_w: u32 = if with_actions { 35 } else { 0 };
    let sl = style::text(subj, left, y, avail.saturating_sub(act_w), 18, colors.text, true);
    p.hdr.add(&sl);
    items.push(anyui::Control::from_id(sl.id()));
    y += 28;

    // Address rows
    let mut row = |caption: &str, list: &[EmailAddress], y: &mut i32, items: &mut Vec<anyui::Control>| {
        if list.is_empty() {
            return;
        }
        let cap = style::text(caption, left, *y, 56, 12, colors.text_secondary, false);
        p.hdr.add(&cap);
        items.push(anyui::Control::from_id(cap.id()));
        let start = left + 58;
        let mut x = start;
        for (i, a) in list.iter().enumerate() {
            let (link, w) = address_link(a, x, *y, 12);
            if x + w as i32 > (left as u32 + avail) as i32 && x > start {
                x = start;
                *y += 20;
                link.set_position(x, *y);
            }
            p.hdr.add(&link);
            items.push(anyui::Control::from_id(link.id()));
            x += w as i32;
            if i + 1 < list.len() {
                let sep = style::text(",", x, *y, 10, 12, colors.text_secondary, false);
                p.hdr.add(&sep);
                items.push(anyui::Control::from_id(sep.id()));
                x += 10;
            }
        }
        *y += 22;
    };
    row(t("From"), core::slice::from_ref(from), &mut y, &mut items);
    row(t("To"), to, &mut y, &mut items);
    row(t("Cc"), cc, &mut y, &mut items);

    // Date in the time zone of the reader
    let date_text = crate::dates::shown(date);
    for (text, x, w) in [(t("Date"), left, 56), (date_text.as_str(), left + 58, avail.saturating_sub(58))] {
        let label = style::text(text, x, y, w, 12, colors.text_secondary, false);
        p.hdr.add(&label);
        items.push(anyui::Control::from_id(label.id()));
    }
    y += 24;

    let mut action_button = None;
    if with_actions {
        let mut actions = format!("{}|{}|{}|-|{}|{}|@mail-forward\x1f{}|{}", t("Text view"), t("Copy text"),
            t("Export..."), t("Reply"), t("Reply All"), t("Forward"), t("Edit as New"));
        if p.unsub.any() {
            actions.push('|');
            actions.push_str(t("Unsubscribe"));
        }
        let menu = anyui::ContextMenu::new(&actions);
        menu.on_item_click(move |e| match e.index {
            0..=2 => header_action(id, e.index as u8),
            4..=8 => header_action(id, e.index as u8 - 1),
            _ => {}
        });
        let button = menu_button(&p.hdr, width.saturating_sub(44) as i32, 7, t("Message actions"), &menu);
        action_button = Some(button.clone());
        items.push(anyui::Control::from_id(button.id()));
        items.push(anyui::Control::from_id(menu.id()));
        for n in p.security.clone() {
            let color = match n.level {
                1 => 0xff34c759,
                2 => 0xffff9f0a,
                3 => 0xffff453a,
                _ => colors.text_secondary,
            };
            let mark = match n.level {
                1 => "\u{2713} ",
                2 => "\u{26a0} ",
                3 => "\u{2717} ",
                _ => "",
            };
            let l = style::text(&format!("{}{}", mark, n.text), left, y, avail, 12, color, false);
            p.hdr.add(&l);
            items.push(anyui::Control::from_id(l.id()));
            y += 20;
        }
        if let Some(inv) = p.invite.clone() {
            // Invitation banner with the answer buttons.
            let title = crate::invite::banner_title(&inv);
            let l = style::text(&title, left, y, avail, 13, colors.text, true);
            p.hdr.add(&l);
            items.push(anyui::Control::from_id(l.id()));
            y += 20;
            let mut when = inv.when_text();
            if !inv.location.is_empty() {
                when.push_str("  \u{b7}  ");
                when.push_str(&inv.location);
            }
            let wl = style::text(&when, left, y, avail, 12, colors.text_secondary, false);
            p.hdr.add(&wl);
            items.push(anyui::Control::from_id(wl.id()));
            y += 22;
            if inv.needs_answer() {
                let mut bx = left;
                for (caption, act) in [(t("Accept"), 8u8), (t("Tentative"), 9), (t("Decline"), 10)] {
                    let pill = style::Pill::new(&p.hdr, bx, y, 96, 24, caption, style::Kind::Secondary);
                    pill.on_click(move |_| header_action(id, act));
                    bx += 104;
                    items.extend(pill.ids().into_iter().map(anyui::Control::from_id));
                }
                y += 30;
            }
        }
    }
    y += 4;
    p.hdr.set_size(width, y as u32);
    p.header_layout = Some(HeaderLayout {
        avatar: av, initial: ini, subject: sl, actions: action_button,
    });
    p.hdr_items = items;
    p.header_scroll.set_scroll_offsets(0, 0);
    fit_header(id, p);
}

fn header_action(id: usize, act: u8) {
    match act {
        0 => toggle_plain(id),
        1 => {
            let text = message_text(id);
            anyui::clipboard_set(&text);
            crate::set_status(anyos_std::i18n::t("Message text copied."));
        }
        2 => export_eml(id),
        3 => compose_from_pane(id, crate::ComposeMode::Reply),
        4 => compose_from_pane(id, crate::ComposeMode::ReplyAll),
        5 => compose_from_pane(id, crate::ComposeMode::Forward),
        6 => compose_from_pane(id, crate::ComposeMode::EditAsNew),
        7 => {
            if let Some(p) = pane(id) {
                let idx = crate::invite::account_for(&p.to_all, &p.cc_all);
                crate::unsub::start(idx, &p.from_addr.to_header_string(), p.unsub.clone());
            }
        }
        8 | 9 | 10 => {
            if let Some(p) = pane(id) {
                let how = match act {
                    8 => Answer::Accept,
                    9 => Answer::Tentative,
                    _ => Answer::Decline,
                };
                if let Some(inv) = p.invite.clone() {
                    let idx = crate::invite::account_for(&p.to_all, &p.cc_all);
                    crate::invite::answer(idx, &inv, &p.from_addr, &p.to_all, how);
                }
            }
        }
        _ => {}
    }
}

/// Reply / forward / edit the message shown in pane `id`.
fn compose_from_pane(id: usize, mode: crate::ComposeMode) {
    let message = if id == crate::app().preview_pane {
        crate::app().current_full_msg.as_ref()
    } else {
        crate::msgview::pane_message(id)
    };
    if let Some(full) = message {
        crate::open_compose_from(mode, full);
    }
}

fn export_eml(id: usize) {
    let Some(p) = pane(id) else { return };
    if p.raw.is_empty() {
        crate::set_status(anyos_std::i18n::t("Message body is not available."));
        return;
    }
    let name = crate::export_file_name(&p.subject);
    if let Some(dest) = anyui::FileDialog::save_file(&name) {
        let ok = anyos_std::fs::write_bytes(&dest, &p.raw).is_ok();
        crate::set_status(&if ok {
            format!("{} {}", anyos_std::i18n::t("Message exported to"), dest)
        } else {
            String::from(anyos_std::i18n::t("Export failed."))
        });
    }
}

// ── Attachments ─────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
enum AttAction {
    Open,
    SaveAs,
    SaveAll,
    Zip,
}

fn set_attachments(id: usize) {
    let Some(p) = pane(id) else { return };
    if p.attachments.is_empty() {
        p.att.set_visible(false);
        html_view::set_footer_height(id, 0);
        return;
    }
    p.att_grid.set_selected_row(u32::MAX);
    let n = p.attachments.len();
    p.att_grid.set_row_count(n as u32);
    for (i, a) in p.attachments.iter().enumerate() {
        p.att_grid.set_cell(i as u32, 0, &display_name(a, i));
        p.att_grid.set_cell(i as u32, 1, &a.content_type);
        p.att_grid.set_cell(i as u32, 2, &anyos_std::i18n::size(a.size));
    }
    if p.att_menu.is_none() {
        add_att_buttons(id);
    }
    pane(id).unwrap().att.set_visible(true);
    update_att_layout(id);
}

fn expanded() -> bool {
    unsafe { *core::ptr::addr_of!(ATT_EXPANDED) }
}

fn toggle_att(id: usize) {
    let Some(p) = pane(id) else { return };
    if p.panel.get_size().1 < ATT_LIST_MIN_H {
        p.att_title.open_popup();
        return;
    }
    unsafe { *core::ptr::addr_of_mut!(ATT_EXPANDED) = !expanded() };
    fit_header(id, p);
    update_att_layout(id);
}

/// Small file label for a tile: `name  size`, shortened.
fn tile_text(a: &Attachment, i: usize) -> String {
    let mut name = display_name(a, i);
    if name.chars().count() > 26 {
        let head: String = name.chars().take(23).collect();
        name = format!("{}...", head);
    }
    format!("{}  {}", name, anyos_std::i18n::size(a.size))
}

/// Lay the attachment panel out: list when expanded, tiles when collapsed.
fn update_att_layout(id: usize) {
    let Some(p) = pane(id) else { return };
    let t = anyos_std::i18n::t;
    let colors = crate::tc();
    // The list needs room; in a small pane the body would vanish.
    let (_, ph) = p.panel.get_size();
    let h = attachment_height(ph);
    let open = h == ATT_PANEL_H;
    let compact = h == ATT_ROW_H;
    for c in p.tiles.drain(..) {
        c.remove();
    }
    // Keep a single selection in the grid, even while the tiles are visible.
    // Number the rows and keep menu delimiters out of attachment names.
    let mut choices = String::new();
    for (i, a) in p.attachments.iter().enumerate() {
        if i != 0 { choices.push('|'); }
        let mark = if p.att_grid.is_row_selected(i as u32) { "✓ " } else { "" };
        choices.push_str(&format!("{}{}. {}", mark, i + 1, safe_name(&display_name(a, i))));
    }
    p.file_choices.set_text(&choices);
    let arrow = if open { "v" } else { ">" };
    p.att_title.set_text(&format!("{} {} ({})", arrow, t("Attachments"), p.attachments.len()));
    p.att_title.set_tooltip(t("Show or hide the attachment list"));
    let title_width = if compact { 105 } else { 162 };
    p.att_title.set_size(title_width, 22);
    if let Some(button) = &p.att_menu {
        button.set_position(20 + title_width as i32, 3);
    }
    let (w, _) = p.panel.get_size();
    p.att_grid.set_size(w.saturating_sub(20), ATT_GRID_H);
    p.att.set_size(w.max(300), h);
    p.att_grid.set_visible(open);
    if !open {
        let mut x = if compact { 58 + title_width as i32 } else { 14 };
        let y = if compact { 5 } else { 38 };
        for (i, a) in p.attachments.iter().enumerate() {
            let text = tile_text(a, i);
            let (tw, _) = anyui::measure_text(&text, 0, 12);
            let tw = tw + 20;
            let spare = w.saturating_sub(x as u32 + 10);
            if tw > spare || (i + 1 < p.attachments.len() && tw + 56 > spare) {
                let more = style::text(&format!("+{}", p.attachments.len() - i),
                    x, y + 2, spare, 13, colors.accent, true);
                more.set_tooltip(t("Show or hide the attachment list"));
                more.set_context_menu(&p.file_choices);
                let popup = more.clone();
                more.on_click(move |_| popup.open_popup());
                p.att.add(&more);
                p.tiles.push(anyui::Control::from_id(more.id()));
                break;
            }
            let sel = p.att_grid.is_row_selected(i as u32);
            let (bg, fg) = if sel { (colors.accent, 0xffffffff) } else { (colors.control_bg, colors.text) };
            let shape = style::rounded(tw, 26, 8, bg);
            shape.set_position(x, y);
            p.att.add(&shape);
            let label = style::text(&text, x, y, tw, 12, fg, false);
            label.set_size(tw, 26);
            label.set_text_align(anyui::TEXT_ALIGN_CENTER);
            label.set_tooltip(t("Click to select or deselect"));
            label.on_click(move |_| toggle_tile(id, i));
            p.att.add(&label);
            p.tiles.push(anyui::Control::from_id(shape.id()));
            p.tiles.push(anyui::Control::from_id(label.id()));
            x += tw as i32 + 8;
        }
    }
    html_view::set_footer_height(id, h);
}

fn toggle_tile(id: usize, i: usize) {
    let Some(p) = pane(id) else { return };
    if i >= p.attachments.len() { return; }
    let row = i as u32;
    p.att_grid.set_row_selected(row, !p.att_grid.is_row_selected(row));
    update_att_layout(id);
}

fn menu_button(parent: &anyui::View, x: i32, y: i32, caption: &str, menu: &anyui::ContextMenu) -> anyui::IconButton {
    let button = anyui::IconButton::new("");
    button.set_position(x, y);
    button.set_size(32, 30);
    button.set_flat_style(true);
    button.set_tooltip(caption);
    button.set_system_icon("dots", anyui::IconType::Outline, crate::tc().text_secondary, 19);
    button.set_context_menu(menu);
    let popup = button.clone();
    button.on_click(move |_| popup.open_popup());
    parent.add(&button);
    button
}

fn add_att_buttons(id: usize) {
    let Some(p) = pane(id) else { return };
    let t = anyos_std::i18n::t;
    let menu = anyui::ContextMenu::new(&format!("{}|{}|{}|{}", t("Open"), t("Save As..."),
        t("Save All..."), t("Save as ZIP...")));
    menu.on_item_click(move |e| {
        let act = match e.index {
            0 => AttAction::Open,
            1 => AttAction::SaveAs,
            2 => AttAction::SaveAll,
            3 => AttAction::Zip,
            _ => return,
        };
        attachment_action(id, act);
    });
    p.att_menu = Some(menu_button(&p.att, 182, 3, t("Attachment actions"), &menu));
}

fn display_name(a: &Attachment, i: usize) -> String {
    if a.filename.trim().is_empty() {
        format!("attachment-{}", i + 1)
    } else {
        a.filename.clone()
    }
}

/// File name safe to create on disk.
fn safe_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    let s = String::from(s.trim().trim_start_matches('.'));
    if s.is_empty() { String::from("attachment") } else { s }
}

/// Indices of the selected attachments (all if none is selected).
fn selected(id: usize, fallback_all: bool) -> Vec<usize> {
    let Some(p) = pane(id) else { return Vec::new() };
    let rows = 0..p.attachments.len();
    let picked: Vec<usize> = rows.clone()
        .filter(|&i| p.att_grid.is_row_selected(i as u32))
        .collect();
    if picked.is_empty() && (fallback_all || p.attachments.len() == 1) {
        rows.collect()
    } else {
        picked
    }
}

fn attachment_action(id: usize, act: AttAction) {
    let Some(p) = pane(id) else { return };
    let t = anyos_std::i18n::t;
    let all_attachments = p.attachments.clone();
    match act {
        AttAction::Open => {
            let sel = selected(id, false);
            let Some(&i) = sel.first() else {
                crate::set_status(t("Select an attachment first."));
                return;
            };
            let a = &all_attachments[i];
            // Nobody else reads the attachment or exchanges it before it opens.
            let path = anyos_std::user_dirs::private_temp().map(|dir| {
                let dir = format!("{}/mail", dir);
                let _ = anyos_std::fs::mkdir(&dir);
                format!("{}/{}", dir, safe_name(&display_name(a, i)))
            }).unwrap_or_default();
            if !path.is_empty() && anyos_std::fs::write_bytes(&path, &a.data).is_ok() {
                anyos_std::process::spawn("/System/bin/open", &format!("open --choose {}", path));
            } else {
                crate::set_status(t("Could not write the attachment."));
            }
        }
        AttAction::SaveAs => {
            let sel = selected(id, false);
            if sel.is_empty() {
                crate::set_status(t("Select an attachment first."));
                return;
            }
            if sel.len() == 1 {
                let a = &all_attachments[sel[0]];
                if let Some(dest) = anyui::FileDialog::save_file(&safe_name(&display_name(a, sel[0]))) {
                    let ok = anyos_std::fs::write_bytes(&dest, &a.data).is_ok();
                    crate::set_status(&if ok { format!("{} {}", t("Saved"), dest) } else { String::from(t("Save failed.")) });
                }
            } else {
                save_into_folder(&all_attachments, &sel);
            }
        }
        AttAction::SaveAll => {
            let all: Vec<usize> = (0..all_attachments.len()).collect();
            save_into_folder(&all_attachments, &all);
        }
        AttAction::Zip => {
            let sel = selected(id, true);
            if sel.is_empty() {
                return;
            }
            if !libzip_client::init() {
                crate::set_status(t("The ZIP library is not available."));
                return;
            }
            let Some(dest) = anyui::FileDialog::save_file(anyos_std::i18n::t("attachments.zip")) else { return };
            let Some(zip) = libzip_client::ZipWriter::new() else {
                crate::set_status(t("The ZIP library is not available."));
                return;
            };
            let mut used = Vec::new();
            for &i in &sel {
                let wanted = safe_name(&display_name(&all_attachments[i], i));
                let Some(name) = unique_name(&mut used, &wanted, |_| Some(false)) else { return };
                zip.add_file(&name, &all_attachments[i].data, true);
            }
            let ok = zip.write_to_file(&dest);
            crate::set_status(&if ok {
                format!("{} {} ({} {})", t("Saved"), dest, sel.len(), t("file(s)"))
            } else {
                String::from(t("Save failed."))
            });
        }
    }
}

/// Save the selected attachment of a pane (used by the application menu).
pub(crate) fn save_selected_attachment(id: usize) {
    attachment_action(id, AttAction::SaveAs);
}

/// Several attachments: one save dialog (folder + file name). The folder is
/// used for all files, the entered name is the name of the first one.
fn save_into_folder(all: &[Attachment], sel: &[usize]) {
    let t = anyos_std::i18n::t;
    let Some(&first) = sel.first() else { return };
    let Some(dest) = anyui::FileDialog::save_file(&safe_name(&display_name(&all[first], first))) else { return };
    let split = dest.rfind('/').map_or(0, |i| i + 1);
    let (prefix, first_name) = dest.split_at(split);
    let dir = prefix.trim_end_matches('/');
    if first_name.is_empty() {
        return;
    }
    // Only the first destination was chosen in the file dialog.
    let mut used = alloc::vec![String::from(first_name)];
    let mut saved = usize::from(anyos_std::fs::write_bytes(&dest, &all[first].data).is_ok());
    for &i in &sel[1..] {
        let wanted = safe_name(&display_name(&all[i], i));
        let Some(name) = unique_name(&mut used, &wanted, |candidate| {
            let path = format!("{}{}", prefix, candidate);
            if path.len() > anyos_std::fs::PATH_MAX {
                return None;
            }
            match anyos_std::fs::lstat_result(&path, &mut [0; 7]) {
                Ok(_) => Some(true),
                Err(anyos_std::error::Error::NotFound) => Some(false),
                Err(_) => None,
            }
        }) else { continue };
        if anyos_std::fs::write_bytes(&format!("{}{}", prefix, name), &all[i].data).is_ok() {
            saved += 1;
        }
    }
    crate::set_status(&format!("{} {} {} {}", t("Saved"), saved, t("file(s) to"), if dir.is_empty() { "/" } else { dir }));
}

// ── HTML → text ─────────────────────────────────────────────────────────────

/// Readable plain text of an HTML document (for the text view and copying).
pub(crate) fn html_to_text(html: &str) -> String {
    let b = html.as_bytes();
    let mut out = String::with_capacity(html.len() / 2);
    let mut i = 0;
    let lower_at = |i: usize, pat: &str| -> bool {
        b.len() >= i + pat.len() && b[i..i + pat.len()].eq_ignore_ascii_case(pat.as_bytes())
    };
    while i < b.len() {
        if b[i] == b'<' {
            // Skip style/script bodies.
            for tag in ["style", "script", "head"] {
                if lower_at(i + 1, tag) && !b.get(i + 1 + tag.len()).map_or(false, |c| c.is_ascii_alphanumeric()) {
                    let end = format!("</{}", tag);
                    let mut j = i + 1;
                    while j < b.len() && !lower_at(j, &end) {
                        j += 1;
                    }
                    while j < b.len() && b[j] != b'>' {
                        j += 1;
                    }
                    i = j + 1;
                    break;
                }
            }
            if i >= b.len() {
                break;
            }
            if b[i] != b'<' {
                continue;
            }
            let mut j = i + 1;
            while j < b.len() && b[j] != b'>' {
                j += 1;
            }
            let tag: String = String::from_utf8_lossy(&b[i + 1..j.min(b.len())]).to_ascii_lowercase();
            let name = tag.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
            match name {
                "br" | "p" | "div" | "tr" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" | "table" | "hr" => {
                    if !out.ends_with('\n') {
                        out.push('\n');
                    }
                    if name == "li" && !tag.starts_with('/') {
                        out.push_str("- ");
                    }
                }
                "td" | "th" if tag.starts_with('/') => out.push('\t'),
                _ => {}
            }
            i = j + 1;
        } else if b[i] == b'&' {
            let mut j = i + 1;
            while j < b.len() && j < i + 10 && b[j] != b';' && b[j] != b' ' && b[j] != b'<' {
                j += 1;
            }
            if j < b.len() && b[j] == b';' {
                let ent = &html[i + 1..j];
                let rep = match ent {
                    "nbsp" => Some(' '),
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ => ent
                        .strip_prefix('#')
                        .and_then(|n| {
                            if let Some(h) = n.strip_prefix('x').or_else(|| n.strip_prefix('X')) {
                                u32::from_str_radix(h, 16).ok()
                            } else {
                                n.parse::<u32>().ok()
                            }
                        })
                        .and_then(char::from_u32),
                };
                if let Some(c) = rep {
                    out.push(c);
                    i = j + 1;
                    continue;
                }
            }
            out.push('&');
            i += 1;
        } else {
            // Copy one UTF-8 char.
            let ch_len = html[i..].chars().next().map_or(1, |c| c.len_utf8());
            let c = &html[i..i + ch_len];
            if c == "\r" || c == "\n" || c == "\t" {
                if !out.ends_with(' ') && !out.ends_with('\n') {
                    out.push(' ');
                }
            } else {
                out.push_str(c);
            }
            i += ch_len;
        }
    }
    // Collapse runs of blank lines.
    let mut cleaned = String::with_capacity(out.len());
    let mut blank = 0;
    for line in out.lines() {
        let l = line.trim_end();
        if l.trim().is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        cleaned.push_str(l.trim_start_matches(' '));
        cleaned.push('\n');
    }
    cleaned
}
