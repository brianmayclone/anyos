//! The symbols in front of the names in the list. They are pictures in
//! physical pixels, so another scale of the screen needs others.

use core::sync::atomic::{AtomicU32, Ordering};
use libanyui_client as ui;

use super::{app, recheck, resolve_icon_path, ICON_SIZE_SMALL, VIEW_ICONS};

/// The scale the visible symbols were made for
static SCALE: AtomicU32 = AtomicU32::new(0);

pub fn fill_list() {
    SCALE.store(ui::theme::get_scale_factor(), Ordering::Relaxed);
    let s = app();
    for row in 0..s.entries.len() {
        let path = resolve_icon_path(s, row);
        if let Some((pixels, w, h)) = s.icon_cache.get_or_load(&path, ICON_SIZE_SMALL) {
            s.grid.set_cell_icon(row as u32, 0, pixels, w, h);
        }
    }
}

/// The window changed its size, maybe because of another scale.
pub fn follow_scale() {
    let scale = ui::theme::get_scale_factor();
    let s = app();
    if s.rename_active || SCALE.swap(scale, Ordering::Relaxed) == scale {
        return;
    }
    if s.view_mode == VIEW_ICONS {
        recheck::rebuild_icons();
    } else {
        fill_list();
    }
}
