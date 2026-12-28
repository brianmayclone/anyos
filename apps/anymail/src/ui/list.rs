// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Mailbox filters, message rows, list actions and drag-and-drop.

use crate::{
    app, columns, conversation, create_filter_from_selected, export_selected_message, extras,
    format_to_list, layout, maildir, mark_messages_flag, move_selected_message_to, on_archive,
    on_delete, on_mark_junk, on_message_selected, rules, search, snooze, tc,
    to_lower, CategoryFilter, ComposeMode, MessageSummary, FLAG_FLAGGED, FLAG_SEEN,
};
use super::{compose::open_compose, preview::{open_selected, OpenKind}};
use anyos_std::{format, vec, String, Vec};
use libanyui_client as anyui;

pub(crate) fn build(background: u32, text: u32, tr: fn(&str) -> &str) -> anyui::DataGrid {
    let grid = anyui::DataGrid::new(800, 300);
    grid.set_columns(&[
        anyui::ColumnDef::new("").width(30),
        anyui::ColumnDef::new(tr("From")).width(180),
        anyui::ColumnDef::new(tr("Subject")).width(300),
        anyui::ColumnDef::new(tr("Category")).width(110),
        anyui::ColumnDef::new(tr("Date")).width(120),
        anyui::ColumnDef::new(tr("Size")).width(70).align(anyui::ALIGN_RIGHT),
    ]);
    grid.set_row_height(32);
    grid.set_header_height(28);
    grid.set_color(background);
    grid.set_text_color(text);
    grid
}

pub(crate) fn bind_filters(body_check: &anyui::Checkbox) {
    body_check.on_checked_changed(|e| {
        search::BODY.store(e.checked, core::sync::atomic::Ordering::Relaxed);
        apply_filters();
    });

    app().search_field.on_text_changed(|_| {
        let mut buf = [0u8; 256];
        let len = app().search_field.get_text(&mut buf);
        app().filter_text = String::from(core::str::from_utf8(&buf[..len as usize]).unwrap_or(""));
        apply_filters();
    });

    app().filter_all.on_click(|_| {
        app().category_filter = CategoryFilter::All;
        apply_filters();
    });

    app().filter_primary.on_click(|_| {
        app().category_filter = CategoryFilter::Primary;
        apply_filters();
    });

    app().filter_transactions.on_click(|_| {
        app().category_filter = CategoryFilter::Transactions;
        apply_filters();
    });

    app().filter_updates.on_click(|_| {
        app().category_filter = CategoryFilter::Updates;
        apply_filters();
    });

    app().filter_promotions.on_click(|_| {
        app().category_filter = CategoryFilter::Promotions;
        apply_filters();
    });

    app().filter_unread.on_click(|_| {
        app().filter_unread_on = !app().filter_unread_on;
        apply_filters();
    });

    app().filter_starred.on_click(|_| {
        app().filter_starred_on = !app().filter_starred_on;
        apply_filters();
    });

    app().filter_attach.on_click(|_| {
        app().filter_attach_on = !app().filter_attach_on;
        apply_filters();
    });
}

pub(crate) fn bind_grid(
    msg_grid: &anyui::DataGrid,
    folder_tree: &anyui::TreeView,
    ctx_menu: &anyui::ContextMenu,
) {
    msg_grid.on_selection_changed(|_| {
        let a = app();
        let row = a.msg_grid.selected_row();
        // A Ctrl-click can leave the focus on an unmarked row. Never use
        // that row for the preview or as a fallback target for deletion.
        if row as usize >= a.messages.len() || !a.msg_grid.is_row_selected(row) {
            let remaining = if a.current_account == usize::MAX {
                None
            } else {
                (0..a.messages.len() as u32).find(|&i| a.msg_grid.is_row_selected(i))
            };
            on_message_selected(remaining.unwrap_or(u32::MAX));
            return;
        }
        if a.current_account == usize::MAX && a.selected_msg_idx == Some(row as usize) {
            return;
        }
        on_message_selected(row);
    });

    msg_grid.on_submit(|_| {
        // Double-click: drafts open in compose, other mails in a tab.
        if let Some(idx) = app().selected_msg_idx {
            if idx < app().messages.len() {
                if app().messages[idx].is_draft() {
                    open_compose(ComposeMode::Draft);
                } else {
                    open_selected(OpenKind::Tab);
                }
            }
        }
    });

    // Drag a row onto a folder. The payload contains the account and UID so
    // a stale visual selection cannot move the wrong message.
    msg_grid.set_selection_mode(anyui::SELECTION_MULTI);
    msg_grid.set_draggable(true);
    msg_grid.on_drag_start(|_| {
        let a = app();
        let indices = selected_indices();
        if indices.is_empty() { return };
        let mut payload = Vec::with_capacity(4 + 4 * indices.len());
        payload.extend_from_slice(&(a.current_account as u32).to_le_bytes());
        for &i in &indices {
            payload.extend_from_slice(&a.messages[i].uid.to_le_bytes());
        }
        anyui::drag_set_payload(anyui::DND_FORMAT_CUSTOM, &payload, anyui::DND_EFFECT_MOVE);
    });
    folder_tree.set_drop_target(true);
    folder_tree.set_drop_formats(anyui::dnd_format_mask(anyui::DND_FORMAT_CUSTOM));
    folder_tree.on_drag_enter(|_| { anyui::drag_accept(anyui::DND_EFFECT_MOVE); });
    folder_tree.on_drop(|_| {
        let (payload, format) = anyui::drag_get_payload();
        if format != anyui::DND_FORMAT_CUSTOM || payload.len() < 8 || payload.len() % 4 != 0 { return; }
        let account = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
        let uids: Vec<u32> = payload[4..]
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        let node = app().folder_tree.hovered();
        let target = app().folders.iter().find(|f| f.node_id == node).map(|f| (f.account_idx, f.folder_name.clone()));
        let Some((target_account, folder)) = target else { return };
        if target_account != account || account != app().current_account { return; }
        // The drag started from the grid selection, which is still current.
        if !uids.iter().all(|u| app().messages.iter().any(|m| m.uid == *u)) { return; }
        move_selected_message_to(&folder, 0, anyos_std::i18n::t("Message moved"));
    });

    ctx_menu.on_item_click(|e| {
        on_context_action(e.index);
    });
}

/// Positions include separators. Copy has no handler. Both deletion commands
/// share on_delete, whose behavior depends on the active mailbox.
pub(super) fn row_items(single: bool, trash: bool) -> String {
    let t = anyos_std::i18n::t;
    let enabled = |yes| if yes { "" } else { "\x1d" };
    format!(
        concat!(
            "{}|{}|@mail-forward\x1f{}|{}|-|{}|{}|{}|",
            "{}{}|{}{}|\x1d{}|{}|-|",
            "{}|{}|{}|{}|{}|{}|-|{}{}|{}{}"
        ),
        t("Reply"), t("Reply All"), t("Forward"), t("Edit as New"),
        t("Mark as Read"), t("Mark as Unread"), t("Toggle Star"),
        enabled(single), t("Mark as Junk"), enabled(single), t("Move to Archive"),
        t("Copy to Folder..."), t("Create Filter from Message..."),
        t("Open in New Tab"), t("Open in New Window"), t("View Source"),
        t("Export Message..."), t("Columns..."), t("Snooze..."),
        enabled(single && !trash), t("Move to Trash"),
        enabled(single && trash), t("Delete Permanently"),
    )
}

fn on_context_action(index: u32) {
    match index {
        0 => open_compose(ComposeMode::Reply),
        1 => open_compose(ComposeMode::ReplyAll),
        2 => open_compose(ComposeMode::Forward),
        3 => open_compose(ComposeMode::EditAsNew),
        5 => {
            // Mark as Read
            mark_messages_flag(&selected_indices(), FLAG_SEEN, true);
        }
        6 => {
            // Mark as Unread
            mark_messages_flag(&selected_indices(), FLAG_SEEN, false);
        }
        7 => {
            // Toggle Star: all selected get the opposite of the first one
            let sel = selected_indices();
            if let Some(&first) = sel.first() {
                let flagged = app().messages[first].is_flagged();
                mark_messages_flag(&sel, FLAG_FLAGGED, !flagged);
            }
        }
        8 => on_mark_junk(),
        9 => on_archive(),
        11 => create_filter_from_selected(),
        13 => open_selected(OpenKind::Tab),
        14 => open_selected(OpenKind::Window),
        15 => open_selected(OpenKind::Source),
        16 => export_selected_message(),
        17 => open_column_chooser(),
        18 => snooze::start(),
        20 if app().current_folder != "Trash" => on_delete(),
        21 if app().current_folder == "Trash" => on_delete(),
        _ => {}
    }
}

pub(crate) fn open_column_chooser() {
    if layout::current() == layout::Layout::Wide {
        layout::apply(layout::Layout::Classic, true);
    }
    columns::open_chooser(|| {
        columns::rebuild(&app().msg_grid);
        refresh_grid();
    });
}

fn category_label(filter: CategoryFilter) -> &'static str {
    match filter {
        CategoryFilter::All => anyos_std::i18n::t("All Mail"),
        CategoryFilter::Primary => anyos_std::i18n::t("Primary"),
        CategoryFilter::Transactions => anyos_std::i18n::t("Transactions"),
        CategoryFilter::Updates => anyos_std::i18n::t("Updates"),
        CategoryFilter::Promotions => anyos_std::i18n::t("Promotions"),
    }
}

fn message_category(summary: &MessageSummary) -> String {
    if summary.category.is_empty() {
        String::from("Primary")
    } else {
        summary.category.clone()
    }
}

fn thread_depth(msg: &MessageSummary, all: &[MessageSummary]) -> usize {
    let mut depth = 0usize;
    let mut parent_id = if !msg.in_reply_to.is_empty() {
        msg.in_reply_to.as_str()
    } else {
        ""
    };

    while !parent_id.is_empty() && depth < 6 {
        if let Some(parent) = all.iter().find(|m| m.message_id == parent_id) {
            depth += 1;
            if !parent.in_reply_to.is_empty() {
                parent_id = parent.in_reply_to.as_str();
            } else {
                break;
            }
        } else {
            break;
        }
    }
    depth
}

fn threaded_subject(msg: &MessageSummary, all: &[MessageSummary]) -> String {
    let depth = thread_depth(msg, all);
    if depth == 0 {
        return msg.subject.clone();
    }
    let mut out = String::new();
    for _ in 0..depth {
        out.push(' ');
        out.push(' ');
    }
    out.push_str("↳ ");
    out.push_str(&msg.subject);
    out
}

fn category_matches(summary: &MessageSummary, filter: CategoryFilter) -> bool {
    let category = message_category(summary);
    match filter {
        CategoryFilter::All => true,
        CategoryFilter::Primary => category == "Primary",
        CategoryFilter::Transactions => category == "Transactions",
        CategoryFilter::Updates => category == "Updates",
        CategoryFilter::Promotions => category == "Promotions",
    }
}

fn category_color(category: &str) -> u32 {
    match category {
        "Primary" => tc().accent,
        "Transactions" => tc().success,
        "Updates" => tc().accent_hover,
        "Promotions" => tc().warning,
        _ => tc().text_secondary,
    }
}

pub(crate) fn update_category_summary() {
    let a = app();
    let unread = a.all_messages.iter().filter(|msg| !msg.is_seen()).count();
    a.category_summary.set_text(&anyos_std::i18n::tf("{} messages   ·   {} unread", &[&a.all_messages.len(), &unread]));
}

/// As before, changes in the combined view last only until reload. A sync
/// worker may still be writing the folder index from an earlier snapshot.
pub(crate) fn mark_unified(indices: &[usize], flag: u32, set: bool) {
    use crate::mail::unified::{apply_flag, selected_uids};
    let a = app();
    for account in &a.config.accounts {
        let id = account.id.as_str();
        let uids = selected_uids(&a.messages, indices, id);
        if uids.is_empty() { continue; }
        apply_flag(&mut a.messages, id, &uids, flag, set);
        apply_flag(&mut a.all_messages, id, &uids, flag, set);
    }
    update_category_summary();
    refresh_grid();
}

/// Category and unread/starred/attachment toggles (without the text query).
pub(crate) fn passes_flag_filters(m: &MessageSummary) -> bool {
    let a = app();
    category_matches(m, a.category_filter)
        && !(a.filter_unread_on && m.is_seen())
        && !(a.filter_starred_on && !m.is_flagged())
        && !(a.filter_attach_on && !m.has_attachment())
}

/// Grid rows are positional. Clear both the marks and the preview before
/// replacing the messages behind those positions.
pub(crate) fn clear_selection(a: &mut crate::state::AppState) {
    a.msg_grid.set_selected_row(u32::MAX);
    a.selected_msg_idx = None;
    a.current_full_msg = None;
    super::msgpane::clear(a.preview_pane);
}

pub(crate) fn apply_filters() {
    let a = app();
    // Grid selection is positional. Filtering can put a different account's
    // message at the same row, even with an identical UID and Message-ID.
    if a.current_account == usize::MAX {
        clear_selection(a);
    }
    let query = a.filter_text.clone();
    let query_lower = to_lower(&query);
    let category_filter = a.category_filter;
    let show_unread = a.filter_unread_on;
    let show_starred = a.filter_starred_on;
    let show_attach = a.filter_attach_on;
    let source: Vec<MessageSummary> =
        if !query_lower.is_empty() && a.current_account < a.config.accounts.len() {
            let account = &a.config.accounts[a.current_account];
            maildir::search_messages(&a.base_dir, &account.id, Some(&a.current_folder), &query)
        } else {
            a.all_messages.clone()
        };

    let any_snoozed = !extras::get().snoozed.is_empty();
    let snooze_account = a.config.accounts.get(a.current_account).map(|x| x.id.clone()).unwrap_or_default();
    let snooze_folder = a.current_folder.clone();
    let snoozed = |m: &MessageSummary| {
        let (account, folder) = match m.inbox_account.as_deref() {
            Some(id) => (id, "INBOX"),
            None => (snooze_account.as_str(), snooze_folder.as_str()),
        };
        any_snoozed && extras::get().is_snoozed(account, folder, m.uid)
    };
    a.messages = source
        .into_iter()
        .filter(|m| !snoozed(m))
        .filter(|m| {
            if !query_lower.is_empty() {
                let from_match = to_lower(m.from.display_short()).contains(&query_lower);
                let subj_match = to_lower(&m.subject).contains(&query_lower);
                let prev_match = to_lower(&m.preview).contains(&query_lower);
                let ref_match = to_lower(&m.references).contains(&query_lower);
                if !from_match && !subj_match && !prev_match && !ref_match {
                    return false;
                }
            }
            if !category_matches(m, category_filter) {
                return false;
            }
            if show_unread && m.is_seen() {
                return false;
            }
            if show_starred && !m.is_flagged() {
                return false;
            }
            if show_attach && !m.has_attachment() {
                return false;
            }
            true
        })
        .collect();

    // Group into conversations: newest conversation first, replies below
    // their parent message.
    {
        let keys: Vec<conversation::Key> = a
            .messages
            .iter()
            .map(|m| conversation::Key {
                message_id: &m.message_id,
                in_reply_to: &m.in_reply_to,
                references: &m.references,
                subject: &m.subject,
                date: &m.date,
            })
            .collect();
        let order: Vec<usize> = conversation::group(&keys).iter().map(|r| r.index).collect();
        drop(keys);
        let mut slots: Vec<Option<MessageSummary>> = core::mem::take(&mut a.messages)
            .into_iter()
            .map(Some)
            .collect();
        a.messages = order.into_iter().filter_map(|i| slots[i].take()).collect();
    }

    // Optionally look into the message texts of everything the header
    // search did not match.
    if search::BODY.load(core::sync::atomic::Ordering::Relaxed) && !query_lower.is_empty() {
        let rest: Vec<MessageSummary> = a
            .all_messages
            .iter()
            .filter(|m| !snoozed(m))
            .filter(|m| !a.messages.iter().any(|h| h.uid == m.uid && h.inbox_account == m.inbox_account))
            .cloned()
            .collect();
        search::start(rest, &query);
    } else {
        search::cancel();
    }

    update_filter_summary();
    refresh_grid();
}

/// Body matches arrive after the initial header search and change the visible count.
pub(crate) fn update_filter_summary() {
    let a = app();
    let unread = a.all_messages.iter().filter(|m| !m.is_seen()).count();
    let filter_text = anyos_std::i18n::tf(
        "{}   ·   {} shown   ·   {} unread",
        &[&category_label(a.category_filter), &a.messages.len(), &unread],
    );
    a.category_summary.set_text(&filter_text);
}

pub(crate) fn refresh_grid() {
    super::events::update_delete(app());
    let a = app();
    let colors = tc();
    let count = a.messages.len();
    let folder = if a.current_account == usize::MAX && a.current_folder == "Unified Inbox" {
        anyos_std::i18n::t("Unified Inbox")
    } else if a.current_folder.eq_ignore_ascii_case("inbox") || a.current_folder.is_empty() {
        anyos_std::i18n::t("Inbox")
    } else {
        super::sidebar::folder_title(a.current_folder.rsplit('/').next().unwrap_or(""))
    };
    a.mailbox_title.set_text(folder);
    a.mailbox_title.set_tooltip(folder);
    a.msg_grid.set_row_count(count as u32);

    if count == 0 {
        return;
    }

    // Build cell data and colors
    if layout::current() == layout::Layout::Wide {
        let mut ink = Vec::with_capacity(count);
        for (row,msg) in a.messages.iter().enumerate() {
            let from = msg.from.display_short();
            let subject = threaded_subject(msg, &a.all_messages);
            let flags = if msg.is_flagged() { "★ " } else if !msg.is_seen() { "•  " } else { "" };
            let date = if msg.date.is_ascii() && msg.date.as_bytes().get(4) == Some(&b'-') {
                let formatted = crate::dates::shown(&msg.date);
                String::from(formatted.split_whitespace().next().unwrap_or(""))
            } else {
                msg.date.chars().take(10).filter(|c| !c.is_control()).collect()
            };
            let clean = |text: &str| -> String {
                text.chars().take(100).map(|c| if c.is_control() { ' ' } else { c }).collect()
            };
            let cell = format!("{}{}\t{}\n{}\n{}", flags, clean(&from), date,
                clean(&subject), clean(&msg.preview));
            a.msg_grid.set_cell(row as u32, 0, &cell);
            ink.push(colors.text);
        }
        a.msg_grid.set_cell_colors(&ink);
        return;
    }
    let cols: Vec<columns::Col> = columns::logical().to_vec();
    let ncols = cols.len().max(1);
    let mut text_colors = vec![colors.text_secondary; count * ncols];
    let bg_colors = vec![0u32; count * ncols];

    for (row, msg) in a.messages.iter().enumerate() {
        let category = message_category(msg);
        for (ci, col) in cols.iter().enumerate() {
            let text = match col {
                columns::Col::Flags => {
                    let mut s = String::new();
                    if msg.is_flagged() {
                        s.push('*');
                    }
                    if !msg.is_seen() {
                        s.push('!');
                    }
                    if msg.has_attachment() {
                        s.push('@');
                    }
                    s
                }
                columns::Col::From => String::from(msg.from.display_short()),
                columns::Col::To => format_to_list(&msg.to),
                columns::Col::Subject => threaded_subject(msg, &a.all_messages),
                columns::Col::Category => category.clone(),
                columns::Col::Date => crate::dates::shown(&msg.date),
                columns::Col::Size => anyos_std::i18n::size(msg.size),
            };
            a.msg_grid.set_cell(row as u32, ci as u32, &text);
        }

        // Determine text color based on message state
        let row_color = if msg.is_deleted() {
            colors.text_disabled
        } else if msg.is_flagged() || !msg.is_seen() {
            colors.text
        } else {
            colors.text_secondary
        };

        let row_color = rules::tags::color_of(&msg.message_id).unwrap_or(row_color);
        for ci in 0..cols.len() {
            text_colors[row * ncols + ci] = row_color;
        }
        if let Some(ci) = columns::index_of(columns::Col::Category) {
            text_colors[row * ncols + ci] = category_color(&category);
        }
    }

    a.msg_grid.set_cell_colors(&text_colors);
    a.msg_grid.set_cell_bg_colors(&bg_colors);
}

/// Move the list selection by one message (J/K and arrow-key navigation).
pub(crate) fn select_relative_message(delta: i32) {
    let a = app();
    if a.messages.is_empty() {
        return;
    }
    let current = a.selected_msg_idx.unwrap_or(if delta < 0 { a.messages.len() } else { 0 });
    let next = if delta < 0 {
        current.saturating_sub(1)
    } else {
        current.saturating_add(1).min(a.messages.len() - 1)
    };
    a.msg_grid.set_selected_row(next as u32);
    on_message_selected(next as u32);
}

/// Only rows marked in the grid may be targets of mailbox actions.
pub(crate) fn selected_indices() -> Vec<usize> {
    let a = app();
    let mut out = Vec::new();
    for row in 0..a.messages.len() {
        if a.msg_grid.is_row_selected(row as u32) {
            out.push(row);
        }
    }
    out
}
