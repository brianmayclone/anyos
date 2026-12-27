// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! The symbols in rows as wide as the window. Only the rows in view have
//! controls. They are used again for other symbols when the page scrolls.

use anyos_std::{String, Vec};
use libanyui_client as anyui;
use anyui::Widget;

const CELL_W: u32 = 84;
const CELL_H: u32 = 76;
const ICON_SIZE: u32 = 32;
const PADDING: u32 = 8;
const SCROLL_BAR: u32 = 16;
/// Longest name that fits below a symbol, in characters
const NAME: usize = 13;

struct Cell {
    container: anyui::StackPanel,
    image: anyui::ImageView,
    label: anyui::Label,
    /// The entry it shows
    entry: Option<usize>,
}

pub struct Grid {
    scroll: anyui::ScrollView,
    page: anyui::View,
    cells: Vec<Cell>,
    columns: usize,
    count: usize,
    selected: Option<usize>,
    on_click: anyui::Callback,
}

fn color(selected: bool) -> u32 {
    if selected { anyui::theme::colors().control_hover } else { 0 }
}

/// Columns of a page of this width, and how many rows are in view at most
pub fn shape(width: u32, height: u32) -> (usize, usize) {
    let columns = (width.saturating_sub(2 * PADDING + SCROLL_BAR) / CELL_W).max(1);
    (columns as usize, (height / CELL_H + 2) as usize)
}

impl Grid {
    pub fn new(win: &anyui::Window, on_scroll: fn(), on_click: anyui::Callback) -> Self {
        let scroll = anyui::ScrollView::new();
        scroll.set_dock(anyui::DOCK_FILL);
        scroll.set_color(anyui::theme::colors().window_bg);
        let page = anyui::View::new();
        page.set_color(anyui::theme::colors().window_bg);
        scroll.add(&page);
        win.add(&scroll);
        scroll.on_scroll(move |_| on_scroll());
        Self { scroll, page, cells: Vec::new(), columns: 1, count: 0, selected: None, on_click }
    }

    /// Shows a different list from its start.
    pub fn show(&mut self, count: usize) {
        self.count = count;
        self.selected = None;
        for cell in &mut self.cells {
            cell.entry = None;
        }
        self.scroll.set_scroll_offsets(0, 0);
    }

    /// Fills the rows in view. `name` and `draw` belong to an entry of the list.
    /// The page has this size in logical pixels.
    pub fn update(&mut self, (width, height): (u32, u32), name: impl Fn(usize) -> String, draw: impl Fn(usize, u32) -> Option<anyui::Icon>) {
        let (columns, rows) = shape(width, height);
        if columns != self.columns || self.cells.len() < columns * rows {
            // Every symbol gets a new place.
            self.columns = columns;
            for cell in &mut self.cells {
                cell.entry = None;
            }
        }
        let all_rows = self.count.div_ceil(columns) as u32;
        // As wide as what the scroll bar leaves
        self.page.set_size(width.saturating_sub(SCROLL_BAR), (all_rows * CELL_H + 2 * PADDING).max(height));
        while self.cells.len() < columns * rows {
            self.add_cell();
        }

        let (_, y) = self.scroll.scroll_offsets();
        let first = (y.max(0) as u32 / CELL_H) as usize * columns;
        let wanted = first..(first + columns * rows).min(self.count);
        // A cell keeps its symbol while that is in view.
        let slots = self.cells.len();
        let size = anyui::dpi::scale_size(ICON_SIZE + 8, anyui::theme::get_scale_factor());
        for entry in wanted.clone() {
            let cell = &mut self.cells[entry % slots];
            if cell.entry == Some(entry) {
                continue;
            }
            cell.entry = Some(entry);
            let full = name(entry);
            let mut short: String = full.chars().take(NAME).collect();
            if short.len() < full.len() {
                short.pop();
                short.push('…');
            }
            cell.label.set_text(&short);
            cell.container.set_tooltip(&full);
            cell.container.set_position(
                (PADDING + (entry % columns) as u32 * CELL_W) as i32,
                (PADDING + (entry / columns) as u32 * CELL_H) as i32,
            );
            cell.container.set_color(color(self.selected == Some(entry)));
            if let Some(icon) = draw(entry, size) {
                icon.apply_to(&cell.image);
            }
            cell.container.set_visible(true);
        }
        for cell in &mut self.cells {
            if !cell.entry.is_some_and(|entry| wanted.contains(&entry)) {
                cell.entry = None;
                cell.container.set_visible(false);
            }
        }
    }

    /// Selects the symbol of a cell and returns its entry.
    pub fn select(&mut self, cell: usize) -> Option<usize> {
        let entry = self.cells.get(cell)?.entry?;
        self.selected = Some(entry);
        for cell in &self.cells {
            cell.container.set_color(color(cell.entry == self.selected));
        }
        Some(entry)
    }

    fn add_cell(&mut self) {
        let container = anyui::StackPanel::vertical();
        container.set_size(CELL_W - 4, CELL_H - 4);
        let image = anyui::ImageView::new(ICON_SIZE, ICON_SIZE);
        image.set_size(CELL_W - 4, ICON_SIZE + 8);
        container.add(&image);
        let label = anyui::Label::new("");
        label.set_size(CELL_W - 4, 28);
        label.set_text_color(anyui::theme::colors().text_secondary);
        label.set_font_size(10);
        label.set_text_align(anyui::TEXT_ALIGN_CENTER);
        container.add(&label);
        container.set_visible(false);
        let id = self.cells.len() as u64;
        anyui::Control::from_id(container.id()).on_click_raw(self.on_click, id);
        self.page.add(&container);
        self.cells.push(Cell { container, image, label, entry: None });
    }
}
