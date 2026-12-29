// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Dry-run preview and the filter log with undo.

use alloc::rc::Rc;
use anyos_std::{format, String, Vec};
use core::cell::RefCell;
use libanyui_client as anyui;
use libanyui_client::Widget;
use crate::ui::style;

use super::engine::Rule;
use super::{apply, log};

fn known_folders() -> Vec<(usize, String)> {
    crate::app().folders.iter().map(|f| (f.account_idx, f.folder_name.clone())).collect()
}

/// Shows what `rules` would do right now and lets the user run it.
pub(crate) fn open_preview(rules: Vec<Rule>, owner: &anyui::Window) {
    let t = anyos_std::i18n::t;
    let a = crate::app();
    let plan = apply::plan_all(&a.base_dir, &rules, &a.config.accounts, &known_folders());

    // A preview can cache bodies even when no rule is applied. Avoid a
    // folder reload that would discard local flags in the unified inbox.
    let mut refresh = false;
    for ((ai, folder, uid), flags) in &plan.attachment_updates {
        let owner = if a.current_account == usize::MAX && folder == "INBOX" {
            Some(a.config.accounts[*ai].id.as_str())
        } else if a.current_account == *ai && a.current_folder == *folder {
            None
        } else {
            continue;
        };
        for rows in [&mut a.all_messages, &mut a.messages] {
            crate::mail::unified::apply_attachment(rows, owner, *uid, *flags);
        }
        refresh = true;
    }
    if refresh {
        crate::ui::list::refresh_grid();
    }

    let win = anyui::Window::new(t("Filter preview"), -1, -1, 900, 520);
    win.set_color(crate::tc().window_bg);
    win.set_modal(owner);
    let head = anyui::Label::new(&format!(
        "{} {} {} {}.{}",
        plan.report.matched,
        t("of"),
        plan.report.checked,
        t("messages would be changed"),
        format!(
            "{}{}",
            if plan.report.skipped_rules.is_empty() {
                String::new()
            } else {
                format!(" {}: {}", t("Invalid rules skipped"), plan.report.skipped_rules.join(", "))
            },
            if plan.report.skipped_dependent.is_empty() {
                String::new()
            } else {
                format!(" {}: {}", t("Skipped, previous rule failed"), plan.report.skipped_dependent.join(", "))
            }
        )
    ));
    head.set_dock(anyui::DOCK_TOP);
    head.set_size(900, 26);
    head.set_text_color(crate::tc().text);
    win.add(&head);

    let bar = anyui::View::new();
    bar.set_dock(anyui::DOCK_BOTTOM);
    bar.set_size(900, 44);
    bar.set_color(crate::tc().window_bg);
    let run = style::Pill::new(&bar, 8, 8, 120, 28, t("Run now"), style::Kind::Primary);
    let close = style::Pill::new(&bar, 136, 8, 100, 28, t("Close"), style::Kind::Secondary);
    win.add(&bar);

    let grid = anyui::DataGrid::new(880, 400);
    grid.set_dock(anyui::DOCK_FILL);
    grid.set_columns(&[
        anyui::ColumnDef::new(t("Rule")).width(140),
        anyui::ColumnDef::new(t("Account")).width(140),
        anyui::ColumnDef::new(t("Folder")).width(90),
        anyui::ColumnDef::new(t("From")).width(170),
        anyui::ColumnDef::new(t("Subject")).width(200),
        anyui::ColumnDef::new(t("Actions")).width(160),
    ]);
    grid.set_color(crate::tc().editor_bg);
    grid.set_text_color(crate::tc().text);
    grid.set_row_count(plan.items.len() as u32);
    for (i, it) in plan.items.iter().enumerate() {
        let acc = a.config.accounts.get(it.account_idx).map(|x| x.label()).unwrap_or("");
        let acts: Vec<String> = it.actions.iter().map(apply::action_text).collect();
        grid.set_cell(i as u32, 0, &it.rules.join(", "));
        grid.set_cell(i as u32, 1, acc);
        grid.set_cell(i as u32, 2, &it.folder);
        grid.set_cell(i as u32, 3, &it.from);
        grid.set_cell(i as u32, 4, &it.subject);
        grid.set_cell(i as u32, 5, &acts.join(", "));
    }
    win.add(&grid);
    run.set_enabled(!plan.items.is_empty());

    // Run now re-plans after every rule, so later rules see the effect of earlier ones.
    run.on_click(move |_| {
        let a = crate::app();
        let rep = apply::run_all(&a.base_dir, &rules, &a.config.accounts, &known_folders());
        win.destroy();
        crate::reload_after_filters(&apply::summary(&rep));
    });
    close.on_click(move |_| win.destroy());
    win.on_close(|_| {});
}

fn fill(grid: &anyui::DataGrid, entries: &[log::Entry]) {
    let a = crate::app();
    grid.set_row_count(entries.len() as u32);
    for (i, e) in entries.iter().enumerate() {
        let acc = a.config.accounts.iter().find(|x| x.id == e.account_id).map(|x| x.label()).unwrap_or("?");
        let r = i as u32;
        grid.set_cell(r, 0, &e.time);
        grid.set_cell(r, 1, &e.rule);
        grid.set_cell(r, 2, acc);
        grid.set_cell(r, 3, &e.folder);
        grid.set_cell(r, 4, &e.subject);
        grid.set_cell(r, 5, &e.describe());
    }
}

/// Newest entries first in the grid; `entries` is stored newest last.
pub(crate) fn open_log() {
    let t = anyos_std::i18n::t;
    let win = anyui::Window::new(t("Filter log"), -1, -1, 900, 480);
    win.set_color(crate::tc().window_bg);

    let bar = anyui::View::new();
    bar.set_dock(anyui::DOCK_BOTTOM);
    bar.set_size(900, 44);
    bar.set_color(crate::tc().window_bg);
    let undo = style::Pill::new(&bar, 8, 8, 140, 28, t("Undo selected"), style::Kind::Secondary);
    let close = style::Pill::new(&bar, 156, 8, 100, 28, t("Close"), style::Kind::Secondary);
    let msg = anyui::Label::new("");
    msg.set_position(270, 12);
    msg.set_size(620, 20);
    msg.set_text_color(crate::tc().text_secondary);
    bar.add(&msg);
    win.add(&bar);

    let grid = anyui::DataGrid::new(880, 400);
    grid.set_dock(anyui::DOCK_FILL);
    grid.set_columns(&[
        anyui::ColumnDef::new(t("Time")).width(120),
        anyui::ColumnDef::new(t("Rule")).width(130),
        anyui::ColumnDef::new(t("Account")).width(140),
        anyui::ColumnDef::new(t("Folder")).width(80),
        anyui::ColumnDef::new(t("Subject")).width(220),
        anyui::ColumnDef::new(t("Actions")).width(180),
    ]);
    grid.set_color(crate::tc().editor_bg);
    grid.set_text_color(crate::tc().text);
    win.add(&grid);

    let mut entries = log::load(&crate::app().base_dir);
    entries.reverse();
    fill(&grid, &entries);
    let entries = Rc::new(RefCell::new(entries));

    {
        let entries = entries.clone();
        undo.on_click(move |_| {
            let row = grid.selected_row() as usize;
            let a = crate::app();
            let mut list = entries.borrow_mut();
            let Some(e) = list.get(row).cloned() else { return };
            if !e.undoable() {
                msg.set_text(anyos_std::i18n::t("This entry cannot be undone."));
                return;
            }
            match apply::undo(&a.base_dir, &a.config.accounts, &e) {
                Ok(()) => {
                    list.remove(row);
                    let mut stored = list.clone();
                    stored.reverse();
                    log::save(&a.base_dir, &stored);
                    fill(&grid, &list);
                    msg.set_text(anyos_std::i18n::t("Undone."));
                    crate::reload_after_filters(anyos_std::i18n::t("Filter action undone"));
                }
                Err(err) => msg.set_text(anyos_std::i18n::t(&err)),
            }
        });
    }
    close.on_click(move |_| win.destroy());
    win.on_close(|_| {});
}
