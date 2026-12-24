//! Folder contents of the file pickers: the Finder's list and icon view, its
//! path bar and the way back and forward. The dialog itself lives in the
//! parent module.

use super::{as_bytes_symbol, child, layout, tr};
use crate::control::{ControlId, ControlKind, DockStyle};
use crate::controls::data_grid::DataGrid;
use crate::{state, syscall};
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::fs::DirEntry;
use anyos_std::icons::{self, MimeDb};

const CELL_W: u32 = 104;
const CELL_H: u32 = 92;
const ICON_LARGE: u32 = 56;
const ICON_SMALL: u32 = 18;
const FLOW_PADDING: i32 = 8;
/// Keeps the last column clear of the scroll bar.
const FLOW_RIGHT: u32 = 14;

pub(super) struct Browser {
    pub list: ControlId,
    scroll: ControlId,
    /// Why the icon view is empty.
    hint: ControlId,
    flow: ControlId,
    crumbs: ControlId,
    pub entries: Vec<DirEntry>,
    cells: Vec<ControlId>,
    /// Selected cell of the icon view. The list keeps its own selection.
    cell: Option<usize>,
    more: Vec<usize>,
    pub as_icons: bool,
    images: Vec<(String, u32, Vec<u32>)>,
    types: MimeDb,
    history: Vec<String>,
    at: usize,
}

fn size_of(id: ControlId) -> (u32, u32) {
    let (mut w, mut h) = (0, 0);
    crate::anyui_get_size(id, &mut w, &mut h);
    (w, h)
}

fn grid(id: ControlId) -> Option<&'static mut DataGrid> {
    let ctrl = state().controls.iter_mut().find(|c| c.id() == id)?;
    crate::control::cast_mut(ctrl, ControlKind::DataGrid)
}

/// Scaled ICO file, `size` in device pixels.
fn load_icon(path: &str, size: u32) -> Option<Vec<u32>> {
    let data = anyos_std::fs::read_to_vec(path).ok()?;
    let info = libimage_client::probe_ico_size(&data, size)?;
    let mut pixels = alloc::vec![0; (info.width * info.height) as usize];
    let mut scratch = alloc::vec![0; info.scratch_needed as usize];
    libimage_client::decode_ico_size(&data, size, &mut pixels, &mut scratch).ok()?;
    if (info.width, info.height) == (size, size) {
        return Some(pixels);
    }
    let mut scaled = alloc::vec![0; (size * size) as usize];
    libimage_client::scale_image(
        &pixels,
        info.width,
        info.height,
        &mut scaled,
        size,
        size,
        libimage_client::MODE_CONTAIN,
    )
    .then_some(scaled)
}

fn shown_name<'a>(folder: &str, entry: &'a DirEntry) -> &'a str {
    anyos_std::i18n::shown_name(folder, &entry.name, entry.is_dir())
}

impl Browser {
    /// `crumbs` is the empty path bar. Both views fill the rest of `window`.
    pub fn new(window: ControlId, crumbs: ControlId, as_icons: bool, compact: bool) -> Self {
        let tc = crate::theme::colors();
        let content = child(window, ControlKind::View, DockStyle::Fill, 0, &[]);
        let list = child(content, ControlKind::DataGrid, DockStyle::Fill, 0, &[]);
        if let Some(grid) = grid(list) {
            let mut columns = Vec::new();
            for (title, layout) in [
                ("Name", &b"\x1f330\x1f0\x1f0\x1e"[..]),
                ("Kind", b"\x1f120\x1f0\x1f0\x1e"),
                ("Size", b"\x1f90\x1f2\x1f0"),
            ] {
                columns.extend_from_slice(tr(title));
                columns.extend_from_slice(layout);
            }
            grid.set_columns_from_data(&columns);
        }
        crate::anyui_datagrid_set_row_height(list, if compact { 24 } else { 28 });
        crate::anyui_datagrid_set_header_height(list, if compact { 24 } else { 28 });
        let scroll = child(content, ControlKind::ScrollView, DockStyle::Fill, 0, &[]);
        crate::anyui_set_color(scroll, tc.window_bg);
        let hint = child(scroll, ControlKind::Label, DockStyle::Top, 24, &[]);
        crate::anyui_set_margin(hint, 0, if compact { 60 } else { 130 }, 0, 0);
        crate::anyui_set_text_color(hint, tc.text_secondary);
        crate::anyui_set_state(hint, 1);
        crate::anyui_set_visible(hint, 0);
        let flow = child(scroll, ControlKind::FlowPanel, DockStyle::Top, 0, &[]);
        crate::anyui_set_margin(flow, 0, 0, FLOW_RIGHT as i32, 0);
        let p = FLOW_PADDING;
        crate::anyui_set_padding(flow, p, p, p, p);
        crate::anyui_set_visible(list, !as_icons as u32);
        crate::anyui_set_visible(scroll, as_icons as u32);
        Self {
            list,
            scroll,
            hint,
            flow,
            crumbs,
            entries: Vec::new(),
            cells: Vec::new(),
            cell: None,
            more: Vec::new(),
            as_icons,
            images: Vec::new(),
            types: MimeDb::load(),
            history: Vec::new(),
            at: 0,
        }
    }

    pub fn selected(&self) -> Option<usize> {
        let index = if self.as_icons {
            self.cell
        } else {
            grid(self.list)?.selected_row()
        };
        index.filter(|&i| i < self.entries.len())
    }

    /// All selected entries, if the program takes several.
    pub fn chosen(&self) -> Vec<usize> {
        if self.as_icons {
            let mut all: Vec<_> = self.more.iter().copied().chain(self.cell).collect();
            all.sort_unstable();
            return all;
        }
        let Some(grid) = grid(self.list) else { return Vec::new() };
        (0..self.entries.len()).filter(|&i| grid.is_row_selected(i)).collect()
    }

    /// Add a cell of the icon view to the selection, or take it away.
    pub fn toggle(&mut self, index: usize) {
        let Some(&id) = self.cells.get(index) else { return };
        let old = self.more.len();
        self.more.retain(|&i| i != index);
        if self.cell == Some(index) {
            self.cell = self.more.pop();
            crate::anyui_set_color(id, 0);
        } else if self.more.len() < old {
            crate::anyui_set_color(id, 0);
        } else {
            self.more.extend(self.cell.replace(index));
            crate::anyui_set_color(id, crate::theme::with_alpha(crate::theme::colors().accent, 60));
        }
    }

    pub fn select(&mut self, index: Option<usize>) {
        if !self.as_icons {
            let row = index.map_or(u32::MAX, |i| i as u32);
            crate::anyui_datagrid_set_selected_row(self.list, row);
            return;
        }
        for i in self.more.drain(..).chain(self.cell) {
            if let Some(&old) = self.cells.get(i) {
                crate::anyui_set_color(old, 0);
            }
        }
        self.cell = index.filter(|&i| i < self.cells.len());
        let Some(index) = self.cell else { return };
        let tint = crate::theme::with_alpha(crate::theme::colors().accent, 60);
        crate::anyui_set_color(self.cells[index], tint);
        // Scroll just far enough to show the whole cell.
        let top = FLOW_PADDING + (index / self.columns()) as i32 * CELL_H as i32;
        let (mut x, mut y) = (0, 0);
        crate::anyui_scrollview_get_offsets(self.scroll, &mut x, &mut y);
        let visible = size_of(self.scroll).1 as i32;
        let wanted = y.min(top).max(top + CELL_H as i32 - visible.max(CELL_H as i32));
        if wanted != y {
            crate::anyui_scrollview_set_offsets(self.scroll, x, wanted);
        }
    }

    fn columns(&self) -> usize {
        let width = size_of(self.scroll).0.saturating_sub(FLOW_RIGHT);
        layout::icon_columns(width, FLOW_PADDING as u32, CELL_W)
    }

    /// The scroll view needs the full height of the wrapped cells.
    pub fn fit(&self) {
        let rows = self.cells.len().div_ceil(self.columns()) as u32;
        let height = 2 * FLOW_PADDING as u32 + rows * CELL_H;
        let (w, h) = size_of(self.flow);
        if h != height {
            crate::anyui_set_size(self.flow, w, height);
        }
    }

    /// Arrow keys of the icon view. The list handles its own.
    pub fn step(&mut self, key: u32) -> bool {
        use crate::control::{KEY_DOWN, KEY_END, KEY_HOME, KEY_LEFT, KEY_RIGHT, KEY_UP};
        let count = self.cells.len();
        if !self.as_icons || count == 0 {
            return false;
        }
        let columns = self.columns();
        let next = match (key, self.cell) {
            (KEY_HOME, _) => 0,
            (KEY_END, _) => count - 1,
            (KEY_LEFT | KEY_RIGHT | KEY_UP | KEY_DOWN, None) => 0,
            (KEY_LEFT, Some(i)) => i.saturating_sub(1),
            (KEY_RIGHT, Some(i)) => (i + 1).min(count - 1),
            (KEY_UP, Some(i)) => i.checked_sub(columns).unwrap_or(i),
            (KEY_DOWN, Some(i)) if i + columns < count => i + columns,
            (KEY_DOWN, Some(i)) => i,
            _ => return false,
        };
        self.select(Some(next));
        true
    }

    fn image(&mut self, path: &str, logical: u32) -> Option<&[u32]> {
        let size = crate::theme::scale(logical);
        let found = self.images.iter().position(|(p, s, _)| p == path && *s == size);
        let index = match found {
            Some(index) => index,
            None => {
                let pixels = load_icon(path, size)?;
                self.images.push((path.into(), size, pixels));
                self.images.len() - 1
            }
        };
        Some(&self.images[index].2)
    }

    /// Show the entries of `folder` in the current view.
    /// Say in both views why there is nothing to see. No text while there is.
    pub fn explain(&self, text: &[u8]) {
        crate::anyui_set_text(self.list, text.as_ptr(), text.len() as u32);
        crate::anyui_set_text(self.hint, text.as_ptr(), text.len() as u32);
        crate::anyui_set_visible(self.hint, !text.is_empty() as u32);
    }

    pub fn fill(&mut self, folder: &str) {
        for id in core::mem::take(&mut self.cells) {
            crate::anyui_remove(id);
        }
        self.cell = None;
        self.more.clear();
        let base = folder.trim_end_matches('/');
        let icons: Vec<String> = self
            .entries
            .iter()
            .map(|e| {
                let path = alloc::format!("{}/{}", base, e.name);
                icons::entry_icon_path(&path, e.is_dir(), &self.types)
            })
            .collect();
        if self.as_icons {
            self.fill_icons(folder, &icons);
        } else {
            self.fill_list(folder, &icons);
        }
    }

    fn fill_list(&mut self, folder: &str, icons: &[String]) {
        let mut data = Vec::new();
        for (index, entry) in self.entries.iter().enumerate() {
            if index > 0 {
                data.push(0x1E);
            }
            data.extend_from_slice(shown_name(folder, entry).as_bytes());
            data.push(0x1F);
            let extension = entry.name.rsplit_once('.').map_or("", |(_, e)| e);
            if entry.is_dir() {
                let app = extension == "app";
                data.extend_from_slice(tr(if app { "Application" } else { "Folder" }));
            } else if extension.is_empty() {
                data.extend_from_slice(tr("File"));
            } else {
                data.extend_from_slice(extension.to_ascii_uppercase().as_bytes());
            }
            data.push(0x1F);
            if !entry.is_dir() {
                let mut buf = [0; 20];
                let size = anyos_std::fmt::fmt_bytes(&mut buf, entry.size as u64);
                data.extend_from_slice(size.as_bytes());
            }
        }
        if self.entries.is_empty() {
            crate::anyui_datagrid_set_row_count(self.list, 0);
        } else if let Some(grid) = grid(self.list) {
            grid.set_data_from_encoded(&data);
        }
        crate::anyui_datagrid_set_selected_row(self.list, u32::MAX);
        crate::anyui_datagrid_set_scroll_offset(self.list, 0);
        let size = crate::theme::scale(ICON_SMALL);
        let list = self.list;
        for (row, path) in icons.iter().enumerate() {
            if let Some(image) = self.image(path, ICON_SMALL) {
                crate::anyui_datagrid_set_cell_icon(list, row as u32, 0, image.as_ptr(), size, size);
            }
        }
    }

    fn fill_icons(&mut self, folder: &str, icons: &[String]) {
        let tc = crate::theme::colors();
        let size = crate::theme::scale(ICON_LARGE);
        for (index, path) in icons.iter().enumerate() {
            let cell = child(self.flow, ControlKind::View, DockStyle::None, 0, &[]);
            crate::anyui_set_size(cell, CELL_W, CELL_H);
            if let Some(ctrl) = state().controls.iter_mut().find(|c| c.id() == cell) {
                ctrl.base_mut().style.radius = 8;
            }
            let picture = child(cell, ControlKind::ImageView, DockStyle::Top, ICON_LARGE, &[]);
            let side = ((CELL_W - ICON_LARGE) / 2) as i32;
            crate::anyui_set_margin(picture, side, 6, side, 2);
            if let Some(image) = self.image(path, ICON_LARGE) {
                crate::anyui_imageview_set_pixels(picture, image.as_ptr(), size, size);
            }
            let name = shown_name(folder, &self.entries[index]);
            let short = layout::shorten(name, CELL_W - 12, |s| measure(s, 12));
            let label = child(cell, ControlKind::Label, DockStyle::Top, 18, short.as_bytes());
            crate::anyui_set_font_size(label, 12);
            crate::anyui_set_text_color(label, tc.text);
            crate::anyui_set_state(label, 1); // centred
            crate::anyui_set_tooltip(cell, name.as_ptr(), name.len() as u32);
            crate::anyui_on_click(cell, super::cell_clicked, index as u64);
            crate::anyui_on_event(
                cell,
                crate::control::EVENT_DOUBLE_CLICK,
                super::cell_opened,
                index as u64,
            );
            self.cells.push(cell);
        }
        crate::anyui_scrollview_set_offsets(self.scroll, 0, 0);
        self.fit();
    }

    /// Change between list and icons and keep the selection.
    pub fn show_as(&mut self, icons: bool, folder: &str) {
        if self.as_icons == icons {
            return;
        }
        let selected = self.selected();
        self.as_icons = icons;
        crate::anyui_set_visible(self.list, !icons as u32);
        crate::anyui_set_visible(self.scroll, icons as u32);
        self.fill(folder);
        self.select(selected);
    }

    pub fn visit(&mut self, folder: &str) {
        if self.history.get(self.at).map(String::as_str) != Some(folder) {
            self.history.truncate(self.at + 1);
            self.history.push(folder.into());
            self.at = self.history.len() - 1;
        }
    }

    pub fn can_go(&self, forward: bool) -> bool {
        if forward {
            self.at + 1 < self.history.len()
        } else {
            self.at > 0
        }
    }

    pub fn go(&mut self, forward: bool) -> Option<String> {
        if !self.can_go(forward) {
            return None;
        }
        self.at = if forward { self.at + 1 } else { self.at - 1 };
        self.history.get(self.at).cloned()
    }

    /// Clickable path. The current folder is always visible.
    pub fn draw_path(&self, folder: &str, width: u32) {
        let tc = crate::theme::colors();
        let old = state()
            .controls
            .iter()
            .find(|c| c.id() == self.crumbs)
            .map(|c| c.base().children.clone());
        for id in old.unwrap_or_default() {
            crate::anyui_remove(id);
        }
        let place = |id: ControlId, x: i32, y: i32, w: u32, h: u32| {
            crate::anyui_set_position(id, x, y);
            crate::anyui_set_size(id, w, h);
        };
        let glyph = |name: &str, color: u32, x: i32, y: i32, size: u32| {
            let id = child(self.crumbs, ControlKind::ImageView, DockStyle::None, 0, &[]);
            place(id, x, y, size, size);
            let (image, side) = as_bytes_symbol(name, color, size);
            crate::anyui_imageview_set_pixels(id, image.as_ptr(), side, side);
        };
        let icon = if folder == "/" { "server" } else { "folder" };
        glyph(icon, tc.accent, 10, 7, 16);
        let root = core::str::from_utf8(tr("Computer")).unwrap_or("/");
        let parts = layout::crumbs(folder, root, width.saturating_sub(44), 18, super::place_title,
            |s| measure(s, 13) + 4);
        let mut x = 33;
        for (index, (text, w, end)) in parts.iter().enumerate() {
            let last = index + 1 == parts.len();
            let id = child(self.crumbs, ControlKind::Label, DockStyle::None, 0, text.as_bytes());
            place(id, x, 0, *w, 30);
            crate::anyui_set_padding(id, 0, 7, 0, 0);
            crate::anyui_set_font_size(id, 13);
            crate::anyui_set_text_color(id, if last { tc.text } else { tc.text_secondary });
            if *end > 0 && !last {
                crate::anyui_on_click(id, super::crumb_clicked, *end as u64);
            }
            x += *w as i32;
            if !last {
                glyph("chevron-right", tc.text_disabled, x + 2, 9, 12);
                x += 18;
            }
        }
    }
}

pub(super) fn measure(text: &str, size: u16) -> u32 {
    let (width, _) = crate::draw::text_size_at(text.as_bytes(), size);
    width as u32
}

/// First free name such as "New Folder 2" in `entries`.
pub(super) fn free_name(entries: &[DirEntry], wanted: &str) -> String {
    let mut name = String::from(wanted);
    let mut n = 2;
    while entries.iter().any(|e| e.name.eq_ignore_ascii_case(&name)) {
        name = alloc::format!("{} {}", wanted, n);
        n += 1;
    }
    name
}

pub(super) fn make_folder(path: &[u8]) -> bool {
    (syscall::mkdir(path) as i32) >= 0
}
