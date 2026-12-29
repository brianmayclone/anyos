// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Pane layouts of the main window.
//!
//! * `Classic`   – folders | list above preview
//! * `Wide`      – folders | list | preview side by side
//! * `TwoPane`   – list above preview, folder pane hidden
//! * `ListOnly`  – folders | list, messages open in tabs or windows
//!
//! The choice is stored in `<mail dir>/layout.conf`.

use alloc::format;
use alloc::string::String;

use libanyui_client as anyui;
use libanyui_client::Widget;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Layout {
    Classic,
    Wide,
    TwoPane,
    ListOnly,
}

impl Layout {
    pub(crate) const ALL: [Layout; 4] = [Layout::Classic, Layout::Wide, Layout::TwoPane, Layout::ListOnly];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Layout::Classic => "classic",
            Layout::Wide => "wide",
            Layout::TwoPane => "two-pane",
            Layout::ListOnly => "list-only",
        }
    }

    fn from_key(s: &str) -> Layout {
        match s.trim() {
            "wide" => Layout::Wide,
            "two-pane" => Layout::TwoPane,
            "list-only" => Layout::ListOnly,
            _ => Layout::Classic,
        }
    }

    pub(crate) fn from_index(i: u32) -> Layout {
        Self::ALL.get(i as usize).copied().unwrap_or(Layout::Classic)
    }
}

struct Panes {
    main_split: anyui::SplitView,
    sidebar: anyui::View,
    content_split: anyui::SplitView,
    preview: anyui::View,
    current: Layout,
    /// Width of a window too narrow for three panes side by side, else 0
    narrow: u32,
    sidebar_min: u32,
    list_height: u32,
}

static mut PANES: Option<Panes> = None;

fn panes() -> Option<&'static mut Panes> {
    unsafe { (*core::ptr::addr_of_mut!(PANES)).as_mut() }
}

fn conf_path(base_dir: &str) -> String {
    format!("{}/layout.conf", base_dir)
}

pub(crate) fn load(base_dir: &str) -> Layout {
    match anyos_std::fs::read_to_string(&conf_path(base_dir)) {
        Ok(s) => Layout::from_key(&s),
        Err(_) => Layout::Wide,
    }
}

fn save(base_dir: &str, layout: Layout) {
    let _ = anyos_std::fs::write_bytes(&conf_path(base_dir), layout.key().as_bytes());
}

pub(crate) fn current() -> Layout {
    panes().map_or(Layout::Classic, |p| p.current)
}

/// Register the panes and show `layout`.
pub(crate) fn init(
    main_split: &anyui::SplitView,
    sidebar: &anyui::View,
    content_split: &anyui::SplitView,
    preview: &anyui::View,
    layout: Layout,
) {
    for s in [main_split, content_split] {
        s.set_min_split(0);
        s.set_max_split(100);
    }
    unsafe {
        *core::ptr::addr_of_mut!(PANES) = Some(Panes {
            main_split: main_split.clone(),
            sidebar: sidebar.clone(),
            content_split: content_split.clone(),
            preview: preview.clone(),
            current: layout,
            narrow: 0,
            sidebar_min: 0,
            list_height: 0,
        });
    }
    // Remember splitter positions the user dragged to (saved by columns::tick).
    main_split.on_split_changed(|e| remember(Some(e.value), None));
    content_split.on_split_changed(|e| remember(None, Some(e.value)));
    apply(layout, false);
}

/// Store a dragged splitter ratio for the current layout.
fn remember(main: Option<u32>, content: Option<u32>) {
    let Some(p) = panes() else { return };
    if p.narrow > 0 {
        return;
    }
    let key = p.current.key();
    let (m0, c0) = crate::columns::split_for(key).unwrap_or_else(|| default_split(p.current));
    crate::columns::set_split(key, main.unwrap_or(m0).min(100), content.unwrap_or(c0).min(100));
}

fn default_split(layout: Layout) -> (u32, u32) {
    let main = if layout == Layout::TwoPane { 0 } else { 20 };
    let content = match layout {
        Layout::Wide => 39,
        Layout::ListOnly => 100,
        _ => 40,
    };
    (main, content)
}

/// Called for every size of the window. A narrow one shows the list above the
/// preview and keeps the folders readable. The chosen layout does not change.
pub(crate) fn fit(width: u32) {
    let Some(p) = panes() else { return };
    let narrow = if width < 700 { width } else { 0 };
    let sidebar_min = if width > 0 && crate::app().config.accounts.len() > 1 {
        let title = anyos_std::i18n::t("Unified Inbox");
        let minimum = anyui::measure_text(title, 1, 14).0 + 62;
        (minimum * 100).div_ceil(width).min(46)
    } else {
        0
    };
    // Keep complete rows above the preview in the stacked reading layout.
    let height = p.content_split.get_size().1;
    let rows = (height.saturating_sub(140) / crate::columns::READING_ROW).max(1);
    let list_height = if narrow > 0 { rows * crate::columns::READING_ROW } else { 0 };
    if p.narrow != narrow || p.sidebar_min != sidebar_min || p.list_height != list_height {
        p.list_height = list_height;
        p.sidebar_min = sidebar_min;
        p.narrow = narrow;
        apply(p.current, false);
    }
}

/// Switch to `layout`; `persist` stores the choice.
pub(crate) fn apply(layout: Layout, persist: bool) {
    let Some(p) = panes() else { return };
    p.current = layout;

    let sidebar = layout != Layout::TwoPane;
    p.sidebar.set_visible(sidebar);
    let saved = crate::columns::split_for(layout.key());
    let (main_ratio, content_ratio) = saved.unwrap_or_else(|| default_split(layout));
    let main_ratio = if p.narrow > 0 {
        (16000 / p.narrow).max(main_ratio).max(p.sidebar_min)
    } else if saved.is_none() {
        main_ratio.max(p.sidebar_min)
    } else {
        main_ratio
    };
    p.main_split.set_split_ratio(if sidebar { main_ratio.clamp(5, 60) } else { 0 });
    p.main_split.set_resizable(sidebar);

    let preview = layout != Layout::ListOnly;
    p.preview.set_visible(preview);
    p.content_split.set_resizable(preview);
    if layout == Layout::Wide && p.narrow == 0 {
        p.content_split.set_orientation(anyui::ORIENTATION_HORIZONTAL);
        p.content_split.set_split_ratio(content_ratio.clamp(10, 90));
    } else {
        p.content_split.set_orientation(anyui::ORIENTATION_VERTICAL);
        p.content_split.set_split_ratio(if preview { content_ratio.clamp(10, 90) } else { 100 });
    }

    if layout == Layout::Wide && p.list_height > 0 {
        p.content_split.set_first_size(p.list_height);
    }
    crate::columns::reading_layout(layout == Layout::Wide);
    if persist {
        crate::refresh_grid();
        save(&crate::app().base_dir, layout);
    }
}

/// Wrap the search options below the categories before the last checkbox clips.
pub(crate) fn fit_filters(
    width: u32,
    bar: &anyui::View,
    categories: &anyui::SegmentedControl,
    body: &anyui::Checkbox,
    attachments: &anyui::Checkbox,
) {
    // Five equal segments leave 110 pixels each for labels such as
    // "Transaktionen". Share the remaining space between the checkboxes.
    let (height, text_pos, file_pos) = match width {
        864.. => (48, (574, 12), (730, 12)),
        384.. => (78, (12, 45), (202, 45)),
        _ => (108, (12, 45), (12, 75)),
    };
    bar.set_size(width, height);
    categories.set_size(width.saturating_sub(24).clamp(1, 550), 30);
    body.set_size(if height == 48 { 144 } else { 170 }, 24);
    attachments.set_size(width.saturating_sub(file_pos.0 as u32 + 12).min(170), 24);
    body.set_position(text_pos.0, text_pos.1);
    attachments.set_position(file_pos.0, file_pos.1);
}
