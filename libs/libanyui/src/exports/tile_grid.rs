use crate::control::{self, ControlId, ControlKind};
use crate::controls::tile_grid::{Picture, TileGrid};
use crate::state;

fn grid(id: ControlId) -> Option<&'static mut TileGrid> {
    state().controls.iter_mut().find(|c| c.id() == id).and_then(|c| control::cast_mut(c, ControlKind::TileGrid))
}

/// One bit of `pinned` for each tile that shows a pin, `pinned_menu` is their
/// context menu, 0 takes that of the others. `adding` shows a tile with a plus
/// at the end.
#[no_mangle]
pub extern "C" fn anyui_tile_grid_set_options(id: ControlId, pinned: u32, pinned_menu: ControlId, adding: u32) {
    if let Some(grid) = grid(id) {
        grid.set_options(pinned, (pinned_menu != 0).then_some(pinned_menu), adding != 0);
    }
}

/// The ARGB picture of a tile. It fills the tile, or stands in its middle as a
/// symbol. New names take all pictures away.
///
/// # Safety
/// `pixels` is null or points to `w * h` values.
#[no_mangle]
pub unsafe extern "C" fn anyui_tile_grid_set_picture(id: ControlId, tile: u32, pixels: *const u32, w: u32, h: u32, fills: u32) {
    let Some(grid) = grid(id) else { return };
    let len = (w as usize).saturating_mul(h as usize);
    let picture = if pixels.is_null() || len == 0 || len > isize::MAX as usize / 4 {
        None
    } else {
        Picture::new(core::slice::from_raw_parts(pixels, len), w, h, fills != 0)
    };
    grid.set_picture(tile as usize, picture);
}

/// Height that shows all tiles in this width.
#[no_mangle]
pub extern "C" fn anyui_tile_grid_full_height(id: ControlId, width: u32) -> u32 {
    grid(id).map_or(0, |grid| grid.full_height(width))
}

/// The move that a change reports: from in the upper, to in the lower half.
/// u32::MAX is none.
#[no_mangle]
pub extern "C" fn anyui_tile_grid_take_move(id: ControlId) -> u32 {
    grid(id).and_then(|grid| grid.take_move()).map_or(u32::MAX, |(from, to)| (from as u32) << 16 | to as u32 & 0xffff)
}
