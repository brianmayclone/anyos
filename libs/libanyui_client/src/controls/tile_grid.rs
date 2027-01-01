use crate::events::SelectionChangedEvent;
use crate::{events, lib, Control, Widget, KIND_TILE_GRID};

leaf_control!(TileGrid, KIND_TILE_GRID);

/// How a picture stands in its tile.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TilePicture {
    /// The upper part of a view fills the tile.
    View,
    /// A symbol in the middle.
    Symbol,
}

impl TileGrid {
    pub fn new() -> Self {
        let id = (lib().create_control)(KIND_TILE_GRID, core::ptr::null(), 0);
        Self { ctrl: Control { id } }
    }

    /// Show tiles with these names, `true` with a pin and `pinned_menu` as the
    /// context menu. Pictures have to be set again. `adding` puts a tile with a
    /// plus at the end.
    pub fn set_tiles<'a>(&self, tiles: impl Iterator<Item = (&'a str, bool)>, pinned_menu: &crate::ContextMenu, adding: bool) {
        let (mut text, mut pinned) = (alloc::string::String::new(), 0);
        for (tile, (name, pin)) in tiles.enumerate() {
            pinned |= (pin as u32).checked_shl(tile as u32).unwrap_or(0);
            let name = name.trim();
            text.extend(if name.is_empty() { "…" } else { name }.chars().map(|c| if c.is_control() { ' ' } else { c }));
            text.push('\n');
        }
        self.ctrl.set_text(&text);
        if let Some(set) = lib().tile_grid_set_options {
            set(self.ctrl.id, pinned, pinned_menu.id(), adding as u32);
        }
    }

    pub fn set_picture(&self, tile: usize, pixels: &[u32], w: u32, h: u32, kind: TilePicture) {
        if let Some(set) = lib().tile_grid_set_picture.filter(|_| pixels.len() as u64 >= w as u64 * h as u64) {
            unsafe { set(self.ctrl.id, tile as u32, pixels.as_ptr(), w, h, (kind == TilePicture::View) as u32) };
        }
    }

    /// Height that shows all tiles in this width.
    pub fn full_height(&self, width: u32) -> u32 {
        lib().tile_grid_full_height.map_or(0, |height| height(self.ctrl.id, width))
    }

    /// The tile that was pressed last. The context menu belongs to it.
    pub fn pressed(&self) -> Option<usize> {
        Some(self.ctrl.get_state()).filter(|&tile| tile != u32::MAX).map(|tile| tile as usize)
    }

    /// A tile was clicked or Enter was pressed. The number behind the last
    /// tile stands for the plus.
    pub fn on_open(&self, f: impl FnMut(&SelectionChangedEvent) + 'static) {
        let (thunk, ud) = with_tile(f);
        (lib().on_click_fn)(self.ctrl.id, thunk, ud);
    }

    /// The delete key was pressed on a tile.
    pub fn on_remove(&self, f: impl FnMut(&SelectionChangedEvent) + 'static) {
        let (thunk, ud) = with_tile(f);
        (lib().on_submit_fn)(self.ctrl.id, thunk, ud);
    }

    /// A tile was dragged, or moved with Ctrl and an arrow key: from, to.
    /// Set the tiles in their new order.
    pub fn on_move(&self, mut f: impl FnMut(usize, usize) + 'static) {
        let (thunk, ud) = events::register(move |id, _| {
            let moved = lib().tile_grid_take_move.map_or(u32::MAX, |take| take(id));
            if moved != u32::MAX {
                f((moved >> 16) as usize, (moved & 0xffff) as usize);
            }
        });
        (lib().on_change_fn)(self.ctrl.id, thunk, ud);
    }
}

fn with_tile(mut f: impl FnMut(&SelectionChangedEvent) + 'static) -> (crate::Callback, u64) {
    events::register(move |id, _| f(&SelectionChangedEvent { id, index: Control::from_id(id).get_state() }))
}
