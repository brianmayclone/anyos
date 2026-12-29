// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Columns of the message list and the view settings that survive a restart.
//!
//! `<mail dir>/view.conf` stores the visible columns (in display order, with
//! widths) and the splitter positions per pane layout. The grid itself only
//! knows widths and the order the user dragged the headers into, so a
//! timer (`tick`) reads them back and saves when something changed.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libanyui_client as anyui;
use libanyui_client::Widget;

use crate::ui::style;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Col {
    Flags,
    From,
    To,
    Subject,
    Category,
    Date,
    Size,
}

impl Col {
    pub(crate) const ALL: [Col; 7] = [Col::Flags, Col::From, Col::To, Col::Subject, Col::Category, Col::Date, Col::Size];

    fn key(self) -> &'static str {
        match self {
            Col::Flags => "flags",
            Col::From => "from",
            Col::To => "to",
            Col::Subject => "subject",
            Col::Category => "category",
            Col::Date => "date",
            Col::Size => "size",
        }
    }

    fn from_key(k: &str) -> Option<Col> {
        Self::ALL.iter().copied().find(|c| c.key() == k)
    }

    pub(crate) fn title(self) -> &'static str {
        let t = anyos_std::i18n::t;
        match self {
            Col::Flags => t("Flags"),
            Col::From => t("From"),
            Col::To => t("To"),
            Col::Subject => t("Subject"),
            Col::Category => t("Category"),
            Col::Date => t("Date"),
            Col::Size => t("Size"),
        }
    }

    fn default_width(self) -> u32 {
        match self {
            Col::Flags => 40,
            Col::From => 180,
            Col::To => 180,
            Col::Subject => 300,
            Col::Category => 110,
            Col::Date => 160,
            Col::Size => 80,
        }
    }
}

struct Prefs {
    /// Visible columns in display order with their widths.
    cols: Vec<(Col, u32)>,
    /// Columns in the order they were given to the grid (logical order).
    logical: Vec<Col>,
    /// (layout key, main split %, content split %).
    splits: Vec<(String, u32, u32)>,
    dirty: bool,
}

static mut PREFS: Option<Prefs> = None;
static mut GRID: Option<anyui::DataGrid> = None;

fn prefs() -> &'static mut Prefs {
    unsafe {
        let p = &mut *core::ptr::addr_of_mut!(PREFS);
        p.get_or_insert_with(|| Prefs {
            cols: default_cols(),
            logical: Vec::new(),
            splits: Vec::new(),
            dirty: false,
        })
    }
}

fn default_cols() -> Vec<(Col, u32)> {
    [Col::Flags, Col::From, Col::Subject, Col::Category, Col::Date, Col::Size]
        .iter()
        .map(|c| (*c, c.default_width()))
        .collect()
}

fn path(base: &str) -> String {
    format!("{}/view.conf", base)
}

pub(crate) fn load(base: &str) {
    let p = prefs();
    let Ok(text) = anyos_std::fs::read_to_string(&path(base)) else { return };
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        if k == "columns" {
            let mut cols = Vec::new();
            for item in v.split(',') {
                let (name, w) = item.split_once(':').unwrap_or((item, ""));
                if let Some(c) = Col::from_key(name.trim()) {
                    if !cols.iter().any(|(x, _)| *x == c) {
                        let width = w.trim().parse::<u32>().unwrap_or(c.default_width()).clamp(30, 1200);
                        cols.push((c, width));
                    }
                }
            }
            if !cols.is_empty() {
                p.cols = cols;
            }
        } else if let Some(layout) = k.strip_prefix("split.") {
            let mut it = v.split(',');
            let a = it.next().and_then(|x| x.trim().parse::<u32>().ok());
            let b = it.next().and_then(|x| x.trim().parse::<u32>().ok());
            if let (Some(a), Some(b)) = (a, b) {
                p.splits.push((String::from(layout), a.min(100), b.min(100)));
            }
        }
    }
}

fn save(base: &str) {
    let p = prefs();
    let mut s = String::from("columns=");
    for (i, (c, w)) in p.cols.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!("{}:{}", c.key(), w));
    }
    s.push('\n');
    for (layout, a, b) in &p.splits {
        s.push_str(&format!("split.{}={},{}\n", layout, a, b));
    }
    let _ = anyos_std::fs::write_bytes(&path(base), s.as_bytes());
    p.dirty = false;
}

/// Stored splitter positions (main, content) of a pane layout.
pub(crate) fn split_for(layout_key: &str) -> Option<(u32, u32)> {
    prefs().splits.iter().find(|(k, _, _)| k == layout_key).map(|(_, a, b)| (*a, *b))
}

/// Remember the splitter positions of a pane layout.
pub(crate) fn set_split(layout_key: &str, main: u32, content: u32) {
    let p = prefs();
    if let Some(e) = p.splits.iter_mut().find(|(k, _, _)| k == layout_key) {
        if e.1 == main && e.2 == content {
            return;
        }
        e.1 = main;
        e.2 = content;
    } else {
        p.splits.push((String::from(layout_key), main, content));
    }
    p.dirty = true;
}

/// Visible columns in the order the grid was last given.
pub(crate) fn logical() -> &'static [Col] {
    &prefs().logical
}

/// Index of `col` in the grid, if visible.
pub(crate) fn index_of(col: Col) -> Option<usize> {
    prefs().logical.iter().position(|c| *c == col)
}

fn column_defs() -> Vec<anyui::ColumnDef> {
    let p = prefs();
    p.logical = p.cols.iter().map(|(c, _)| *c).collect();
    p.cols
        .iter()
        .map(|(c, w)| {
            let d = anyui::ColumnDef::new(if *c == Col::Flags { "" } else { c.title() }).width(*w);
            if *c == Col::Size {
                d.align(anyui::ALIGN_RIGHT)
            } else {
                d
            }
        })
        .collect()
}

/// Create the grid with the saved columns.
pub(crate) fn build_grid(background: u32, text: u32) -> anyui::DataGrid {
    let grid = anyui::DataGrid::new(800, 300);
    grid.set_columns(&column_defs());
    grid.set_row_height(32);
    grid.set_header_height(28);
    grid.set_color(background);
    grid.set_text_color(text);
    unsafe { *core::ptr::addr_of_mut!(GRID) = Some(grid.clone()) };
    grid
}

/// Apply a changed column set to the grid (data must be refilled after).
pub(crate) fn rebuild(grid: &anyui::DataGrid) {
    grid.set_columns(&column_defs());
}

pub(crate) const READING_ROW: u32 = 84;

pub(crate) fn reading_layout(wide: bool) {
    let Some(grid) = (unsafe { (*core::ptr::addr_of!(GRID)).as_ref() }) else { return };
    if wide {
        prefs().logical.clear();
        grid.set_columns(&[anyui::ColumnDef::new(anyos_std::i18n::t("Messages")).width(284)]);
        grid.set_row_height(READING_ROW);
        grid.set_header_height(0);
    } else {
        grid.set_row_indents(&[]);
        for row in 0..grid.row_count() {grid.set_cell_icon(row,0,&[],0,0);}
        rebuild(grid);
        grid.set_row_height(32);
        grid.set_header_height(28);
    }
}

/// Read widths and header order back from the grid; save if they changed.
pub(crate) fn tick(base: &str) {
    let p = prefs();
    if let Some(grid) = unsafe { (*core::ptr::addr_of!(GRID)).as_ref() } {
        let n = p.logical.len();
        if n == 0 && grid.column_count() == 1 {
            let width = grid.get_size().0.saturating_sub(16).max(64);
            if grid.column_width(0) != width { grid.set_column_width(0, width); }
        }
        if n > 0 && grid.column_count() as usize == n {
            let mut cols = Vec::new();
            for pos in 0..n {
                let li = grid.display_column(pos as u32);
                if li < 0 || li as usize >= n {
                    cols.clear();
                    break;
                }
                let w = grid.column_width(li as u32).clamp(30, 1200);
                cols.push((p.logical[li as usize], w));
            }
            if cols.len() == n && cols != p.cols {
                p.cols = cols;
                p.dirty = true;
            }
        }
    }
    if p.dirty {
        save(base);
    }
}

/// Dialog: choose which columns the list shows. `apply` runs after OK.
pub(crate) fn open_chooser(apply: fn()) {
    let t = anyos_std::i18n::t;
    let colors = crate::tc();
    let win = anyui::Window::new(t("Columns"), -1, -1, 300, 340);
    win.set_color(colors.window_bg);
    let head = style::text(t("Show these columns in the message list:"), 16, 14, 270, 13, colors.text_secondary, false);
    win.add(&head);
    let mut boxes: Vec<(Col, anyui::Checkbox)> = Vec::new();
    let mut y = 44;
    for c in Col::ALL {
        let cb = anyui::Checkbox::new(c.title());
        cb.set_position(20, y);
        cb.set_size(250, 24);
        cb.set_state(if index_of(c).is_some() { 1 } else { 0 });
        win.add(&cb);
        boxes.push((c, cb));
        y += 30;
    }
    let ok = style::Pill::new(&win, 16, 290, 120, 30, t("OK"), style::Kind::Primary);
    let cancel = style::Pill::new(&win, 148, 290, 120, 30, t("Cancel"), style::Kind::Secondary);
    let w = win.clone();
    cancel.on_click(move |_| w.destroy());
    let w = win.clone();
    ok.on_click(move |_| {
        let p = prefs();
        let mut cols: Vec<(Col, u32)> = Vec::new();
        // Keep the current order; new columns go to the end.
        for (c, wd) in p.cols.clone() {
            if boxes.iter().any(|(b, cb)| *b == c && cb.get_state() != 0) {
                cols.push((c, wd));
            }
        }
        for (c, cb) in &boxes {
            if cb.get_state() != 0 && !cols.iter().any(|(x, _)| x == c) {
                cols.push((*c, c.default_width()));
            }
        }
        if cols.is_empty() {
            cols.push((Col::Subject, Col::Subject.default_width()));
        }
        p.cols = cols;
        p.dirty = true;
        w.destroy();
        apply();
    });
}
