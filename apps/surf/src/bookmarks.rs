// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Bookmark manager for Surf (Firefox-style).
//!
//! Uses a TreeView for hierarchical folder/bookmark display.
//! Each entry in `BookmarkStore.roots` is either a folder (with children)
//! or a bookmark (with a URL).

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use libanyui_client as ui_lib;
use ui_lib::Widget;

use crate::config::{self, BookmarkItem};
use crate::state;
use crate::tab;
use crate::ui;

// ═══════════════════════════════════════════════════════════
// Node mapping — flat tree index ↔ nested bookmark path
// ═══════════════════════════════════════════════════════════

/// Path into the nested `BookmarkStore.roots` tree.
/// For example, `[1, 0, 2]` means `roots[1].children[0].children[2]`.
#[derive(Clone)]
struct NodeMapping {
    path: Vec<usize>,
    is_folder: bool,
}

static mut BM_WIN_ID: u32 = 0;
static mut BM_TREE_ID: u32 = 0;
static mut BM_SELECTION_BUTTONS: [u32; 2] = [0; 2];
static mut BM_SELECTED: i32 = -1;
static mut BM_NODE_MAP: Option<Vec<NodeMapping>> = None;

fn node_map() -> &'static mut Vec<NodeMapping> {
    unsafe { BM_NODE_MAP.get_or_insert_with(Vec::new) }
}

fn selected_idx() -> i32 {
    unsafe { BM_SELECTED }
}

fn set_selected(idx: i32) {
    unsafe {
        BM_SELECTED = idx;
        // The root row and an empty selection are never actionable.
        for button in BM_SELECTION_BUTTONS {
            if button != 0 {
                ui_lib::Control::from_id(button).set_enabled(idx > 0);
            }
        }
    }
}

// ═══════════════════════════════════════════════════════════
// Tree population
// ═══════════════════════════════════════════════════════════

fn populate_children(
    tree: &ui_lib::TreeView,
    parent_id: u32,
    items: &[BookmarkItem],
    path_prefix: &[usize],
    map: &mut Vec<NodeMapping>,
) {
    for (i, item) in items.iter().enumerate() {
        let label = if item.is_folder {
            item.title.clone()
        } else if item.url.is_empty() {
            item.title.clone()
        } else {
            anyos_std::format!("{} — {}", item.title, item.url)
        };
        let node_id = tree.add_child(parent_id, &label);
        let mut path = Vec::from(path_prefix);
        path.push(i);
        map.push(NodeMapping {
            path: path.clone(),
            is_folder: item.is_folder,
        });
        // Set favicon icon on the tree node if available.
        if !item.icon.is_empty() && item.icon_w > 0 {
            tree.set_node_icon(node_id, &item.icon, item.icon_w, item.icon_h);
        }
        if item.is_folder {
            tree.set_expanded(node_id, true);
            populate_children(tree, node_id, &item.children, &path, map);
        }
    }
}

fn refresh_tree() {
    let tree_id = unsafe { BM_TREE_ID };
    if tree_id == 0 {
        return;
    }
    let tree = ui_lib::TreeView::from_id(tree_id);
    tree.clear();

    let map = node_map();
    map.clear();

    // Dummy root entry (index 0 in map = root node of all bookmarks).
    let root_id = tree.add_root(t("Bookmarks"));
    map.push(NodeMapping {
        path: Vec::new(),
        is_folder: true,
    });

    let st = state();
    let roots_clone: Vec<BookmarkItem> = st.bookmarks.roots.clone();
    populate_children(&tree, root_id, &roots_clone, &[], map);

    tree.set_expanded(root_id, true);
    set_selected(-1);
}

// ═══════════════════════════════════════════════════════════
// Data helpers
// ═══════════════════════════════════════════════════════════

/// Resolve a path to a mutable reference to the parent's children vec
/// and the final index. Returns None if the path is empty (root level).
fn resolve_parent_and_index<'a>(
    roots: &'a mut Vec<BookmarkItem>,
    path: &[usize],
) -> Option<(&'a mut Vec<BookmarkItem>, usize)> {
    match path.split_first() {
        None => None,
        Some((&idx, rest)) if rest.is_empty() => {
            if idx >= roots.len() {
                None
            } else {
                Some((roots, idx))
            }
        }
        Some((&idx, rest)) => {
            let item = roots.get_mut(idx)?;
            resolve_parent_and_index(&mut item.children, rest)
        }
    }
}

/// Get the children vec that a path points into for insertion.
fn resolve_folder<'a>(
    roots: &'a mut Vec<BookmarkItem>,
    path: &[usize],
) -> &'a mut Vec<BookmarkItem> {
    match path.split_first() {
        None => roots,
        Some((&idx, rest)) => {
            if idx >= roots.len() {
                roots
            } else {
                let children = &mut roots[idx].children;
                resolve_folder(children, rest)
            }
        }
    }
}

// ═══════════════════════════════════════════════════════════
// Add / Edit / Delete operations
// ═══════════════════════════════════════════════════════════

/// The window for the name and, except for a folder, the address of an entry.
/// `done` gets both once a name is there, and the address if there is one.
fn open_dialog(title: &str, action: &str, name: &str, url: Option<&str>, done: impl Fn(String, String) + 'static) {
    let win = ui_lib::Window::new(title, -1, -1, 440, if url.is_some() { 172 } else { 134 });
    let bar = ui_lib::View::new();
    bar.set_dock(ui_lib::DOCK_BOTTOM);
    bar.set_size(440, 50);
    win.add(&bar);
    let panel = ui_lib::View::new();
    panel.set_dock(ui_lib::DOCK_FILL);
    win.add(&panel);

    let line = |text: &str, value: &str, y: i32| {
        let label = ui_lib::Label::new(text);
        label.set_position(16, y + 6);
        label.set_size(88, 20);
        panel.add(&label);
        let field = ui_lib::TextField::new();
        field.set_position(108, y);
        field.set_size(316, 28);
        field.set_text(value);
        panel.add(&field);
        field
    };
    let name = Rc::new(line(t("Name:"), name, 16));
    let url = url.map(|url| Rc::new(line(t("Address:"), url, 54)));

    let ok = ui_lib::Button::new(action);
    ok.set_position(314, 8);
    ok.set_size(110, 32);
    ui_lib::form::primary(&ok);
    bar.add(&ok);
    let cancel = ui_lib::Button::new(t("Cancel"));
    cancel.set_position(194, 8);
    cancel.set_size(110, 32);
    bar.add(&cancel);

    let window = win.id();
    let fields = [Some(name.clone()), url.clone()];
    let first = name.id();
    let finish = Rc::new(move || {
        for field in [Some(&name), url.as_ref()].into_iter().flatten() {
            if config::get_field_text(field).trim().is_empty() {
                field.focus();
                return;
            }
        }
        done(config::get_field_text(&name), url.as_ref().map_or(String::new(), |field| config::get_field_text(field)));
        let st = state();
        config::save(&st.config, &st.bookmarks);
        refresh_tree();
        ui_lib::Window::from_id(window).destroy();
    });
    for field in fields.into_iter().flatten() {
        let finish = finish.clone();
        field.on_submit(move |_| finish());
    }
    ok.on_click(move |_| finish());
    cancel.on_click(move |_| ui_lib::Window::from_id(window).destroy());
    win.on_key_down(move |e| {
        if e.keycode == ui_lib::KEY_ESCAPE {
            ui_lib::Window::from_id(window).destroy();
        }
    });
    ui_lib::Control::from_id(first).focus();
}

/// The icon that this tab already shows. Asking the server here would stop
/// the whole browser until it answers.
fn icon_of(tab: &tab::TabState) -> (Vec<u32>, u32, u32) {
    if tab.favicon_pixels.is_empty() {
        return (Vec::new(), 0, 0);
    }
    config::scale_icon(&tab.favicon_pixels, tab.favicon_w, tab.favicon_h, config::FAVICON_SIZE)
}

fn open_add_dialog(is_folder: bool) {
    let st = state();
    let tab = &st.tabs[st.active_tab];
    let (heading, name, url) = if is_folder {
        (t("New Folder"), "", None)
    } else {
        (t("Add Bookmark"), tab.page_title.as_str(), Some(tab.url_text.as_str()))
    };
    open_dialog(heading, t("Add"), name, url, move |title, url| {
        let shown = state().tabs.iter().find(|tab| tab.url_text == url && !tab.favicon_pixels.is_empty());
        let (icon, icon_w, icon_h) = shown.map_or((Vec::new(), 0, 0), icon_of);
        let item = BookmarkItem { title, url, is_folder, children: Vec::new(), icon, icon_w, icon_h };

        // Insert into selected folder, or at root level.
        let st = state();
        let sel = selected_idx();
        let map = node_map();
        if sel > 0 && (sel as usize) < map.len() && map[sel as usize].is_folder {
            let path = map[sel as usize].path.clone();
            resolve_folder(&mut st.bookmarks.roots, &path).push(item);
        } else {
            st.bookmarks.roots.push(item);
        }
    });
}

fn open_edit_dialog() {
    let sel = selected_idx();
    if sel <= 0 {
        return;
    }
    let map = node_map();
    if (sel as usize) >= map.len() {
        return;
    }
    let path = map[sel as usize].path.clone();
    let Some((parent, idx)) = resolve_parent_and_index(&mut state().bookmarks.roots, &path) else { return };
    let (title, url) = (parent[idx].title.clone(), (!parent[idx].is_folder).then(|| parent[idx].url.clone()));

    open_dialog(t("Edit"), t("Save"), &title, url.as_deref(), move |title, url| {
        if let Some((parent, idx)) = resolve_parent_and_index(&mut state().bookmarks.roots, &path) {
            parent[idx].title = title;
            if !parent[idx].is_folder {
                parent[idx].url = url;
            }
        }
    });
}

fn delete_selected() {
    let sel = selected_idx();
    if sel <= 0 {
        return;
    }
    let map = node_map();
    if (sel as usize) >= map.len() {
        return;
    }
    let path = map[sel as usize].path.clone();

    let st = state();
    if let Some((parent, idx)) = resolve_parent_and_index(&mut st.bookmarks.roots, &path) {
        if idx < parent.len() {
            parent.remove(idx);
        }
    }

    config::save(&st.config, &st.bookmarks);
    refresh_tree();
}

fn open_selected() {
    let sel = selected_idx();
    if sel <= 0 {
        return;
    }
    let map = node_map();
    if (sel as usize) >= map.len() || map[sel as usize].is_folder {
        return;
    }
    let path = map[sel as usize].path.clone();

    let st = state();
    if let Some((parent, idx)) = resolve_parent_and_index(&mut st.bookmarks.roots, &path) {
        let url = parent[idx].url.clone();
        if !url.is_empty() {
            st.tabs[st.active_tab].url_text = url.clone();
            ui::show_address(&url);
            tab::navigate(&url);
        }
    }
}

fn open_selected_in_new_tab() {
    let sel = selected_idx();
    if sel <= 0 {
        return;
    }
    let map = node_map();
    if (sel as usize) >= map.len() || map[sel as usize].is_folder {
        return;
    }
    let path = map[sel as usize].path.clone();

    let st = state();
    if let Some((parent, idx)) = resolve_parent_and_index(&mut st.bookmarks.roots, &path) {
        let url = parent[idx].url.clone();
        if !url.is_empty() {
            ui::add_tab();
            let st = state();
            st.tabs[st.active_tab].url_text = url.clone();
            ui::show_address(&url);
            tab::navigate(&url);
        }
    }
}

// ═══════════════════════════════════════════════════════════
// Public API
// ═══════════════════════════════════════════════════════════

/// Add the current page as a bookmark (Ctrl+D).
pub fn add_current_page() {
    let st = state();
    let tab = &st.tabs[st.active_tab];
    let title = if tab.page_title.is_empty() {
        tab.url_text.clone()
    } else {
        tab.page_title.clone()
    };
    let url = tab.url_text.clone();
    if url.is_empty() {
        return;
    }

    let (icon, icon_w, icon_h) = icon_of(tab);

    st.bookmarks.roots.push(BookmarkItem {
        title,
        url,
        is_folder: false,
        children: Vec::new(),
        icon,
        icon_w,
        icon_h,
    });
    config::save(&st.config, &st.bookmarks);

    // Refresh tree if bookmark manager is open.
    refresh_tree();
}

/// Open the bookmark manager window.
pub fn open_bookmark_manager() {
    let bm_win_id = unsafe { BM_WIN_ID };
    if bm_win_id != 0 {
        // Already open — bring to front.
        let win = ui_lib::Control::from_id(bm_win_id);
        win.set_visible(true);
        refresh_tree();
        return;
    }

    let win = ui_lib::Window::new(t("Bookmarks"), -1, -1, 650, 480);

    // ── Toolbar ──
    let toolbar = ui_lib::View::new();
    toolbar.set_dock(ui_lib::DOCK_TOP);
    toolbar.set_size(0, 36);
    win.add(&toolbar);

    let mut x = 8;
    let mut button = |text: &str| {
        let button = ui_lib::Button::new(text);
        let width = ui_lib::measure_text(text, 0, 13).0 + 28;
        button.set_position(x, 4);
        button.set_size(width, 28);
        toolbar.add(&button);
        x += width as i32 + 6;
        button
    };
    let btn_add = button(t("Add Bookmark"));
    let btn_folder = button(t("New Folder"));
    let btn_edit = button(t("Edit"));
    let btn_delete = button(t("Delete"));

    // ── TreeView ──
    let tree = ui_lib::TreeView::new(650, 400);
    tree.set_dock(ui_lib::DOCK_FILL);

    // ── Context menu ──
    let ctx = ui_lib::ContextMenu::new(&anyos_std::format!(
        "{}|{}|-|{}|{}|-|{}",
        t("Open"), t("Open in New Tab"), t("Edit"), t("Delete"), t("New Folder")
    ));
    tree.set_context_menu(&ctx);

    // ── Status bar ──
    let status = ui_lib::Label::new("");
    status.set_dock(ui_lib::DOCK_BOTTOM);
    status.set_size(0, 24);
    status.set_font_size(12);
    status.set_padding(8, 4, 0, 0);
    win.add(&status);
    win.add(&tree);

    let win_id = win.id();
    let tree_id = tree.id();
    let status_id = status.id();

    unsafe {
        BM_WIN_ID = win_id;
        BM_TREE_ID = tree_id;
        BM_SELECTION_BUTTONS = [btn_edit.id(), btn_delete.id()];
    }

    // Populate tree.
    refresh_tree();

    // ── Callbacks ──
    tree.on_selection_changed(move |e| {
        set_selected(e.index as i32);
        // Update status bar with URL of selected bookmark.
        let map = node_map();
        let idx = e.index as usize;
        if idx < map.len() && !map[idx].is_folder {
            let path = map[idx].path.clone();
            let st = state();
            if let Some((parent, i)) = resolve_parent_and_index(&mut st.bookmarks.roots, &path) {
                let lbl = ui_lib::Control::from_id(status_id);
                lbl.set_text(&parent[i].url);
            }
        } else {
            let lbl = ui_lib::Control::from_id(status_id);
            lbl.set_text("");
        }
    });

    tree.on_enter(move |_| {
        open_selected();
    });

    ctx.on_item_click(|e| {
        match e.index {
            0 => open_selected(),            // Open
            1 => open_selected_in_new_tab(), // Open in New Tab
            // 2 = separator
            3 => open_edit_dialog(), // Edit
            4 => delete_selected(),  // Delete
            // 5 = separator
            6 => open_add_dialog(true), // New Folder
            _ => {}
        }
    });

    btn_add.on_click(|_| {
        open_add_dialog(false);
    });
    btn_folder.on_click(|_| {
        open_add_dialog(true);
    });
    btn_edit.on_click(|_| {
        open_edit_dialog();
    });
    btn_delete.on_click(|_| {
        delete_selected();
    });

    win.on_key_down(move |e| {
        if e.keycode == ui_lib::KEY_ESCAPE {
            closed();
            ui_lib::Window::from_id(win_id).destroy();
        }
    });
    win.on_close(|_| closed());
}

fn closed() {
    unsafe {
        BM_WIN_ID = 0;
        BM_TREE_ID = 0;
        BM_SELECTION_BUTTONS = [0; 2];
    }
}
