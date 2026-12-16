//! Task selection is a thread ID plus row kind. A sorted or filtered
//! DataGrid index alone is never sufficient to identify a process.
use super::{app, render, sample};
use crate::{format::*, graph::*, icon_cache::Icons, model::Groups, types::*};
use alloc::{format, string::String, vec::Vec};
use anyos_std::{process, sys};
use core::fmt::Write;
use libanyui_client as ui;
use ui::ColumnDef;

pub struct Table {
    search: ui::SearchField,
    grid: ui::DataGrid,
    focus: ui::Button,
    end: ui::Button,
    detail: ui::Canvas,
    selected: Option<(u32, bool)>,
    pub pending: Option<(u32, u32)>,
    expanded: Vec<u32>,
    rows: Vec<DisplayRow>,
    icons: Icons,
    row_icons: Vec<u32>,
    data: String,
    previous: String,
    indents: Vec<u16>,
    colors: Vec<u32>,
    columns: usize,
    width: u32,
}

impl Table {
    pub fn new(win: &ui::Window) -> Self {
        let search = ui::SearchField::new();
        search.set_placeholder("Name or ID");
        let grid = ui::DataGrid::new(1, 1);
        grid.set_font_size(12);
        grid.set_header_height(28);
        grid.set_row_height(27);
        grid.set_indent_column(0);
        let focus = ui::Button::new("Show window");
        let end = ui::Button::new("End task");
        let detail = ui::Canvas::new(1, 1);
        win.add(&search);
        win.add(&grid);
        win.add(&focus);
        win.add(&end);
        win.add(&detail);
        Self {
            search,
            grid,
            focus,
            end,
            detail,
            selected: None,
            pending: None,
            expanded: Vec::new(),
            rows: Vec::new(),
            icons: Icons::default(),
            row_icons: Vec::new(),
            data: String::new(),
            previous: String::new(),
            indents: Vec::new(),
            colors: Vec::new(),
            columns: 0,
            width: 0,
        }
    }

    pub fn layout(&mut self, visible: bool, side: u32, width: u32, height: u32) {
        self.grid.set_visible(visible);
        self.search.set_visible(visible);
        self.focus.set_visible(visible);
        self.end.set_visible(visible);
        self.detail.set_visible(visible);
        if !visible {
            return;
        }
        let x = side as i32 + 16;
        let w = width.saturating_sub(32);
        let actions = if w >= 335 { 214 } else { 96 };
        self.focus.set_visible(w >= 335);
        self.search.set_position(x, 69);
        self.search.set_size(w.saturating_sub(actions), 29);
        self.focus.set_position(x + w as i32 - 204, 69);
        self.focus.set_size(110, 29);
        self.end.set_position(x + w as i32 - 86, 69);
        self.end.set_size(86, 29);
        self.grid.set_position(x, 110);
        self.grid.set_size(w, height.saturating_sub(177));
        self.detail.set_position(x, height as i32 - 65);
        self.detail.set_size(w, 65);
        // Preserve user-adjusted widths and column order when switching
        // tabs, changing theme, or resizing vertically.
        if self.width == w && self.columns > 0 {
            return;
        }
        self.width = w;
        let sizing = [
            ("CPU", 65),
            ("MiB", 75),
            ("State", 80),
            ("TID", 53),
            ("Read KiB/s", 94),
            ("Write KiB/s", 94),
            ("Net KiB/s", 88),
        ];
        let mut available = w.saturating_sub(15);
        let mut count = 1;
        for (_, n) in sizing {
            if available < n + 145 {
                break;
            }
            available -= n;
            count += 1;
        }
        let mut cols = Vec::new();
        cols.push(ColumnDef::new("Process").width(available));
        for &(name, n) in sizing.iter().take(count - 1) {
            let c = ColumnDef::new(name).width(n);
            cols.push(if name == "State" {
                c
            } else {
                c.align(ui::ALIGN_RIGHT).numeric()
            });
        }
        self.columns = count;
        self.grid.set_columns(&cols);
        self.row_icons.clear();
        self.previous.clear();
    }

    fn key(&self, tasks: &[TaskEntry], r: DisplayRow) -> (u32, bool) {
        (tasks[r.task_idx].tid, r.child)
    }

    pub fn refresh(&mut self, tasks: &[TaskEntry], groups: &Groups) {
        let mut buf = [0; 128];
        let n = (self.search.get_text(&mut buf) as usize).min(buf.len());
        let query = core::str::from_utf8(&buf[..n]).unwrap_or("");
        self.expanded
            .retain(|tid| tasks.binary_search_by_key(tid, |t| t.tid).is_ok());
        groups.visible(tasks, &self.expanded, query, &mut self.rows);
        self.data.clear();
        self.indents.clear();
        self.colors.clear();
        self.colors.resize(self.rows.len() * self.columns, 0);
        let tc = ui::theme::colors();
        for (i, &r) in self.rows.iter().enumerate() {
            if i > 0 {
                self.data.push('\x1e');
            }
            let t = &tasks[r.task_idx];
            if r.count > 1 {
                let sign = if self.rows.get(i + 1).is_some_and(|next| next.child) {
                    "−"
                } else {
                    "+"
                };
                let _ = write!(self.data, "{} {} ({})", sign, t.name(), r.count);
            } else {
                self.data.push_str(t.name());
            }
            let u = r.usage;
            let col = i * self.columns;
            if r.child {
                self.colors[col] = tc.text_secondary;
            }
            self.indents.push(if r.child { 16 } else { 0 });
            for j in 1..self.columns {
                self.data.push('\x1f');
                match j {
                    1 => {
                        let _ = write!(self.data, "{}.{}%", u.cpu / 10, u.cpu % 10);
                        if u.cpu > 0 {
                            self.colors[col + j] = accent(ResourceView::Cpu);
                        }
                    }
                    2 => {
                        let _ = write!(self.data, "{}.{}", u.pages / 256, u.pages % 256 * 10 / 256);
                    }
                    3 => {
                        self.data.push_str(state_name(u.state));
                        self.colors[col + j] = if u.state == 1 {
                            accent(ResourceView::Network)
                        } else {
                            tc.text_secondary
                        };
                    }
                    4 => {
                        let _ = write!(self.data, "{}", t.tid);
                    }
                    _ => {
                        let n = match j {
                            5 => u.read,
                            6 => u.write,
                            _ => u.network(),
                        };
                        let _ = write!(self.data, "{}.{}", n / 1024, n % 1024 * 10 / 1024);
                    }
                }
            }
            if self.selected == Some(self.key(tasks, r)) && r.count == 1 {
                self.colors[col..col + self.columns].fill(0);
            }
        }
        let scroll = self.grid.scroll_offset();
        let changed = self.data != self.previous;
        if changed {
            if self.rows.is_empty() {
                self.grid.set_row_count(0);
            } else {
                self.grid.set_data_raw(self.data.as_bytes());
            }
        }
        core::mem::swap(&mut self.data, &mut self.previous);
        if !self.rows.is_empty() {
            self.grid.set_row_indents(&self.indents);
            self.grid.set_cell_colors(&self.colors);
        }
        self.row_icons.resize(self.rows.len(), u32::MAX);
        for (idx, r) in self.rows.iter().enumerate() {
            let t = &tasks[r.task_idx];
            if self.row_icons[idx] == t.tid {
                continue;
            }
            let icon = self.icons.get(t.name());
            if !icon.is_empty() {
                self.grid
                    .set_cell_icon(idx as u32, 0, icon, ICON_SIZE, ICON_SIZE);
            } else {
                self.grid.set_cell_icon(idx as u32, 0, &[0], 1, 1);
            }
            self.row_icons[idx] = t.tid;
        }
        let row = self
            .selected
            .and_then(|key| self.rows.iter().position(|&r| self.key(tasks, r) == key));
        if row.is_none() {
            self.selected = None;
            self.pending = None;
        }
        // Group headers toggle on each click. Keep the leader for window
        // focus but release the grid selection to allow another click.
        let index = row
            .filter(|&i| self.rows[i].count == 1)
            .map_or(u32::MAX, |i| i as u32);
        if self.grid.selected_row() != index {
            self.grid.set_selected_row(index);
            self.grid.set_scroll_offset(scroll);
        }
        self.info(tasks);
    }

    fn selection<'a>(&self, tasks: &'a [TaskEntry]) -> Option<(&'a TaskEntry, DisplayRow)> {
        let key = self.selected?;
        let row = *self.rows.iter().find(|r| self.key(tasks, **r) == key)?;
        Some((&tasks[row.task_idx], row))
    }

    fn info(&self, tasks: &[TaskEntry]) {
        let selected = self.selection(tasks);
        self.focus.set_enabled(selected.is_some());
        self.end
            .set_enabled(selected.is_some_and(|(t, r)| can_end(t, r)));
        self.end.set_text(if self.pending.is_some() {
            "Confirm"
        } else {
            "End task"
        });
        let tc = ui::theme::colors();
        let cv = Surface::begin(&self.detail, tc.window_bg);
        if let Some((t, r)) = selected {
            let mut ubuf = [0; 32];
            let n = process::getusername(t.uid, &mut ubuf) as usize;
            let owner = ubuf
                .get(..n)
                .and_then(|b| core::str::from_utf8(b).ok())
                .unwrap_or("—");
            let info = if r.count > 1 {
                format!(
                    "{} · {} threads · TID {} · {}",
                    t.name(),
                    r.count,
                    t.tid,
                    owner
                )
            } else {
                format!(
                    "{}   ·   TID {}   ·   {}   ·   {}-bit   ·   Priority {}",
                    t.name(),
                    t.tid,
                    owner,
                    arch_name(t.arch),
                    t.priority
                )
            };
            cv.text(2, 10, cv.w - 4, 13, tc.text, &info);
            let u = r.usage;
            if self.pending.is_some() {
                cv.text(
                    2,
                    33,
                    cv.w - 4,
                    12,
                    tc.destructive,
                    "Confirm within 5 s. Unsaved data may be lost.",
                );
            } else {
                cv.text(
                    2,
                    33,
                    cv.w - 4,
                    12,
                    tc.text_secondary,
                    &format!(
                        "Read {}    Write {}    Network {}",
                        speed(u.read),
                        speed(u.write),
                        speed(u.network())
                    ),
                );
            }
        } else {
            let text = if self.rows.is_empty() {
                "No matching tasks"
            } else {
                "Select a task for details. Expand a group to view its threads."
            };
            cv.text(2, 20, cv.w - 4, 12, tc.text_secondary, text);
        }
    }

    pub fn expire_confirmation(&mut self) -> bool {
        if self
            .pending
            .is_some_and(|(_, time)| sys::uptime_ms().wrapping_sub(time) > 5000)
        {
            self.pending = None;
            true
        } else {
            false
        }
    }
}

fn can_end(t: &TaskEntry, r: DisplayRow) -> bool {
    t.tid > 3 && t.tid != process::getpid() && !t.name().starts_with("idle") && r.count == 1
}

pub fn wire() {
    app().table.search.on_text_changed(|_| {
        let a = app();
        a.table.pending = None;
        a.table.grid.set_scroll_offset(0);
        a.table.refresh(&a.tasks, &a.groups);
    });
    app().table.grid.on_selection_changed(|e| {
        let a = app();
        let table = &mut a.table;
        table.pending = None;
        if let Some(&r) = table.rows.get(e.index as usize) {
            let key = table.key(&a.tasks, r);
            table.selected = Some(key);
            if r.count > 1 {
                if let Some(i) = table.expanded.iter().position(|&t| t == key.0) {
                    table.expanded.remove(i);
                } else {
                    table.expanded.push(key.0);
                }
                table.refresh(&a.tasks, &a.groups);
                return;
            }
        } else {
            table.selected = None;
        }
        table.refresh(&a.tasks, &a.groups);
    });
    app().table.focus.on_click(|_| {
        if let Some((tid, _)) = app().table.selected {
            ui::focus_by_tid(tid);
        }
    });
    app().table.end.on_click(|_| {
        let a = app();
        let Some((t, row)) = a.table.selection(&a.tasks) else {
            return;
        };
        if !can_end(t, row) {
            return;
        }
        let tid = t.tid;
        let now = sys::uptime_ms();
        if !a
            .table
            .pending
            .is_some_and(|(id, when)| id == tid && now.wrapping_sub(when) <= 5000)
        {
            a.table.pending = Some((tid, now));
            a.table.info(&a.tasks);
            return;
        }
        a.table.pending = None;
        let result = process::kill(tid);
        ui::show_notification(
            "Activity Monitor",
            if result == 0 {
                "Task ended"
            } else {
                "Unable to end task"
            },
            None,
            2500,
        );
        a.table.selected = None;
        sample(a);
        render(a);
    });
}
