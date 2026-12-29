// SPDX-License-Identifier: MIT
//! The popup owns its cross-folder results. Never put foreign UIDs into
//! the active mailbox's editable selection.
use crate::{app, search, storage::maildir, tc, MessageSummary};
use anyos_std::{format, i18n::t, String, Vec};
use libanyui_client as ui;
use ui::Widget;

struct Hit {
    account: String,
    folder: String,
    row: MessageSummary,
}

pub(crate) struct Suggestions {
    preview: usize,
    panel: ui::View,
    scope: ui::SegmentedControl,
    field: ui::SegmentedControl,
    grid: ui::DataGrid,
    title: ui::Label,
    visible: bool,
    results: Vec<Hit>,
    pending: Vec<(String, String)>,
    rows: Vec<MessageSummary>,
    source: (String, String),
    query: String,
}

impl Suggestions {
    pub fn new(win: &ui::Window, preview: usize) -> Self {
        let panel = ui::View::new();
        panel.set_size(356, 148);
        panel.set_style(ui::STYLE_RADIUS, 12);
        panel.set_style(ui::STYLE_SHADOW_INSET, 12);
        panel.set_color(tc().card_bg);
        let scope =
            ui::SegmentedControl::new(&format!("{}|{}", t("All Mailboxes"), t("This Mailbox")));
        let field = ui::SegmentedControl::new(&format!("{}|{}", t("Subject"), t("Entire Message")));
        for (i, s) in [&scope, &field].iter().enumerate() {
            s.set_style(ui::STYLE_ACTIVE_BG, if ui::theme::is_light() { 0xffffffff } else { 0xff616166 });
            s.set_style(ui::STYLE_ACTIVE_TEXT, tc().text);
            s.set_position(24, 24 + i as i32 * 38);
            s.set_size(308, 30);
            s.set_state(1);
            panel.add(*s);
            s.on_active_changed(|_| changed());
        }
        let title =
            super::style::text(t("Suggestions"), 28, 100, 296, 12, tc().text_secondary, true);
        panel.add(&title);
        let grid = ui::DataGrid::new(308, 120);
        grid.set_position(24, 124);
        grid.set_columns(&[ui::ColumnDef::new("").width(288)]);
        grid.set_header_height(0);
        grid.set_row_height(60);
        grid.set_color(tc().card_bg);
        grid.set_text_color(tc().text);
        panel.add(&grid);
        grid.on_selection_changed(|e| open(e.index as usize));
        panel.set_visible(false);
        win.add(&panel);
        Self {
            preview,
            panel,
            scope,
            field,
            grid,
            title,
            visible: false,
            results: Vec::new(),
            pending: Vec::new(),
            rows: Vec::new(),
            source: Default::default(),
            query: String::new(),
        }
    }
    pub fn subjects(&self) -> bool {
        self.field.get_state() == 0
    }
    fn all(&self) -> bool {
        self.scope.get_state() == 0
    }
    pub fn hide(&mut self) {
        if self.visible {
            self.panel.set_visible(false);
            super::msgpane::cover_empty(self.preview, false);
            self.visible = false;
            self.rows.clear();
            self.pending.clear();
            self.results.clear();
        }
    }
    pub fn resize(&self, width: u32) {
        self.panel
            .set_position(width.saturating_sub(356) as i32, 42);
    }
    fn render(&self, first: usize) {
        let busy = !self.rows.is_empty() || !self.pending.is_empty();
        self.title.set_text(t(if self.results.is_empty() && !busy {
            "No results"
        } else if busy {
            "Searching..."
        } else {
            "Suggestions"
        }));
        let height = self.results.len().min(2) as u32 * 60;
        self.panel.set_size(356, 148 + height);
        self.grid.set_visible(height > 0);
        self.grid.set_size(308, height);
        self.grid.set_row_count(self.results.len() as u32);
        for (i, h) in self.results.iter().enumerate().skip(first) {
            let line = format!(
                "{}\n{} · {}",
                h.row.subject,
                h.row.from.display_short(),
                super::sidebar::folder_title(&h.folder)
            );
            self.grid.set_cell(i as u32, 0, &line);
        }
    }
}

pub fn changed() {
    super::list::clear_selection(app());
    super::list::apply_filters();
    let a = app();
    let s = &mut a.suggestions;
    s.hide();
    if a.filter_text.trim().is_empty() {
        return;
    }
    s.query = a.filter_text.trim().to_ascii_lowercase();
    s.grid.set_selected_row(u32::MAX);
    s.grid.set_scroll_offset(0);
    if s.all() {
        for fi in a.folders.iter().rev() {
            if let Some(acc) = a.config.accounts.get(fi.account_idx) {
                s.pending.push((acc.id.clone(), fi.folder_name.clone()));
            }
        }
    }
    s.visible = true;
    super::msgpane::cover_empty(s.preview, true);
    s.resize(a.win.get_size().0);
    s.panel.set_visible(true);
    s.panel.bring_to_front();
    current_hits();
}

pub fn current_hits() {
    let a = app();
    let s = &mut a.suggestions;
    if !s.visible {
        return;
    }
    if !s.all() {
        s.results.clear();
        for row in a.messages.iter().take(12) {
            let (account, folder) = match &row.inbox_account {
                Some(id) => (id.clone(), String::from("INBOX")),
                None => match a.config.accounts.get(a.current_account) {
                    Some(acc) => (acc.id.clone(), a.current_folder.clone()),
                    None => continue,
                },
            };
            s.results.push(Hit {
                account,
                folder,
                row: row.clone(),
            });
        }
    }
    s.render(0);
}

pub fn tick() {
    let a = app();
    let s = &mut a.suggestions;
    if !s.visible {
        return;
    }
    if !a.mailbar.search.has_focus()
        && !s.scope.has_focus()
        && !s.field.has_focus()
        && !s.grid.has_focus()
    {
        s.hide();
        return;
    }
    if !s.all() {
        return;
    }
    if s.rows.is_empty() {
        let Some((id, folder)) = s.pending.pop() else {
            return;
        };
        s.rows = maildir::load_index(&maildir::index_path(&a.base_dir, &id, &folder));
        s.rows.reverse();
        s.source = (id, folder);
    }
    let old = s.results.len();
    let subjects = s.subjects();
    for _ in 0..12 {
        let Some(row) = s.rows.pop() else { break };
        let (id, folder) = &s.source;
        let found = if subjects {
            row.subject.to_ascii_lowercase().contains(&s.query)
        } else {
            row.matches_summary(&s.query)
                || (s.query.len() >= search::MIN_QUERY
                    && maildir::load_message(&maildir::message_path(
                        &a.base_dir,
                        id,
                        folder,
                        row.uid,
                    ))
                    .is_some_and(|raw| search::body_matches(&raw, s.query.as_bytes())))
        };
        if found {
            s.results.push(Hit {
                account: id.clone(),
                folder: folder.clone(),
                row,
            });
        }
    }
    if old != s.results.len() || s.rows.is_empty() {
        s.render(old);
    }
}

fn open(i: usize) {
    let a = app();
    let Some(h) = a.suggestions.results.get(i) else {
        return;
    };
    if !a.config.accounts.iter().any(|acc| acc.id == h.account) {
        return;
    }
    let path = maildir::message_path(&a.base_dir, &h.account, &h.folder, h.row.uid);
    let Some(raw) = maildir::load_message(&path) else {
        crate::set_status("Message not downloaded");
        return;
    };
    let mut row = h.row.clone();
    row.inbox_account = Some(h.account.clone());
    a.suggestions.hide();
    crate::msgview::open_tab(crate::message_source::parse(&raw, &row));
}
