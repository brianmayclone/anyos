//! Reconcile external changes on return to a folder, without navigating.
//! Run at the start of the next frame, after queued clicks on the old rows.
extern crate alloc;

use self::alloc::collections::BTreeMap;
use super::{
    app, icon_focused_index, icon_set_selected, populate_grid, read_entries, refresh_view,
    selection, show_count, ui, update_grid_selection, selection_shown, FileEntry,
    Vec, VIEW_ICONS,
};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use libfiles::volumes;

static PENDING: AtomicBool = AtomicBool::new(false);

// Allow the full anyUI double-click interval after release. Also defer
// during a press, but bound that delay: unconsumed wheel events can send
// a synthetic MouseDown without a matching MouseUp.
static RESUME_AT: AtomicU32 = AtomicU32::new(0);

/// Keep the same control and file under both clicks, in either view.
pub fn protect_clicks(control: &ui::Control) {
    control.on_mouse_down_raw(pointer, 0);
    control.on_mouse_up_raw(pointer, 0);
    control.on_drag_end_raw(pointer, 0);
}

extern "C" fn pointer(_: u32, event: u32, _: u64) {
    let delay = if event == ui::EVENT_MOUSE_DOWN {
        2000
    } else {
        1000
    };
    RESUME_AT.store(
        anyos_std::sys::uptime_ms().wrapping_add(delay),
        Ordering::Relaxed,
    );
}

pub fn leave() {
    RESUME_AT.store(0, Ordering::Relaxed);
    PENDING.store(false, Ordering::Relaxed);
}

pub fn request() {
    PENDING.store(true, Ordering::Relaxed);
    retry();
}

pub fn retry() {
    if PENDING.load(Ordering::Relaxed) {
        ui::marshal_dispatch(check, 0);
    }
}

extern "C" fn check(_: u64) {
    let s = app();
    if s.editing_path || s.rename_active || s.copying.is_some() || s.network_task.is_some() {
        return;
    }
    let remaining = RESUME_AT
        .load(Ordering::Relaxed)
        .wrapping_sub(anyos_std::sys::uptime_ms());
    if remaining <= 2000 {
        return;
    }
    if !PENDING.swap(false, Ordering::Relaxed) || !volumes::local(&s.cwd) {
        return;
    }
    let Some(entries) = read_entries(&s.cwd) else {
        return;
    };
    if entries == s.entries {
        return;
    }

    // Match actual names, including extensions, regardless of display order.
    let by_name: BTreeMap<_, _> = entries
        .iter()
        .enumerate()
        .map(|(i, entry)| (entry.name_str(), i as u32))
        .collect();
    let rows: Vec<_> = s
        .entries
        .iter()
        .map(|entry| by_name.get(entry.name_str()).copied().unwrap_or(u32::MAX))
        .collect();
    if s.view_mode == VIEW_ICONS {
        icons(entries, &rows);
    } else {
        list(entries, &rows);
    }
    show_count();
}

fn list(entries: Vec<FileEntry>, rows: &[u32]) {
    let s = app();
    // Remap before removing rows so even a selection near the end survives.
    if entries.len() > rows.len() {
        s.grid.set_row_count(entries.len() as u32);
    }
    let fallback = (!s.grid.remap_selection(rows)).then(selection::names);
    app().entries = entries;
    // set_data clamps the existing scroll offset to the new content.
    populate_grid();
    if let Some(names) = fallback {
        selection::select(&names);
    }
    update_grid_selection();
}

/// The same files again, with the same ones selected
pub fn rebuild_icons() {
    let entries = core::mem::take(&mut app().entries);
    let rows: Vec<u32> = (0..entries.len() as u32).collect();
    icons(entries, &rows);
}

fn icons(entries: Vec<FileEntry>, rows: &[u32]) {
    let s = app();
    let (x, y) = s.icon_scroll.scroll_offsets();
    let anchor = rows.get(s.icon_anchor).copied().unwrap_or(u32::MAX);
    // A Shift-click changes the rename target without moving the anchor.
    let active = rows.get(s.grid.selected_row() as usize).copied();
    let selected = core::mem::take(&mut s.icon_selected);
    s.entries = entries;
    refresh_view();
    for (&row, marked) in rows.iter().zip(selected) {
        if marked && row != u32::MAX {
            icon_set_selected(row as usize, true);
        }
    }
    app().icon_anchor = anchor as usize;
    let current = icon_focused_index();
    let s = app();
    if anchor == u32::MAX {
        s.icon_anchor = current.unwrap_or(0);
    }
    // The hidden grid supplies the target for Rename and the context menu.
    s.grid.set_row_count(s.entries.len() as u32);
    s.grid
        .set_selected_row(active.unwrap_or_else(|| current.map_or(u32::MAX, |i| i as u32)));
    s.icon_scroll.set_scroll_offsets(x, y);
    selection_shown();
}
