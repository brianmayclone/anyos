//! Tiles: places, dragging, keys and pictures.
use crate::control::*;
use crate::tile_grid::{picture::{round, scaled}, TileGrid, NONE};

fn grid(tiles: usize, width: u32) -> TileGrid {
    let names: Vec<String> = (0..tiles).map(|n| format!("t{n}")).collect();
    let mut grid = TileGrid::new(TextControlBase::new(ControlBase::new(1, 0, 0, 0, width, 600)));
    grid.set_text(names.join("\n").as_bytes());
    grid
}

/// The tile below a point, or `NONE`.
fn at(grid: &mut TileGrid, x: i32, y: i32) -> u32 {
    grid.handle_mouse_down(x, y, 2);
    grid.state_val()
}

#[test]
fn tiles_use_the_columns_that_fit() {
    let mut wide = grid(6, 1000);
    assert_eq!((at(&mut wide, 600, 60), at(&mut wide, 5, 60)), (2, NONE));
    assert_eq!(at(&mut wide, 330, 200), 5);
    let mut narrow = grid(6, 200);
    assert_eq!((at(&mut narrow, 100, 60), at(&mut narrow, 100, 200)), (0, 1));
    assert_eq!((wide.full_height(1000), wide.full_height(200)), (292, 896));
    assert_eq!(grid(0, 200).full_height(200), 12);
}

#[test]
fn a_dragged_tile_moves_and_opens_nothing() {
    let mut grid = grid(4, 1000);
    grid.set_options(0, None, true);
    // A small movement is still a click.
    grid.handle_mouse_down(200, 60, 1);
    grid.handle_mouse_move(203, 60);
    grid.handle_mouse_up(203, 60, 1);
    assert!(grid.handle_click(203, 60, 1).fire_click && grid.take_move().is_none());
    grid.handle_mouse_down(200, 60, 1);
    grid.handle_mouse_move(600, 70);
    assert!(grid.handle_mouse_up(600, 70, 1).fire_change);
    assert!(!grid.handle_click(600, 70, 1).fire_click);
    assert_eq!((grid.take_move(), grid.take_move()), (Some((0, 2)), None));
    // The plus opens, but cannot be dragged, and nothing goes behind it.
    grid.handle_mouse_down(200, 200, 1);
    assert_eq!(grid.state_val(), 4);
    grid.handle_mouse_move(700, 60);
    grid.handle_mouse_up(200, 200, 1);
    assert!(grid.handle_click(200, 200, 1).fire_click && grid.take_move().is_none());
    grid.handle_mouse_down(200, 60, 1);
    grid.handle_mouse_move(200, 210);
    grid.handle_mouse_up(200, 210, 1);
    assert_eq!(grid.take_move(), None, "the cell of the plus is no target");
}

#[test]
fn only_tiles_have_a_menu() {
    let mut grid = grid(3, 1000);
    grid.base_mut().context_menu = Some(70);
    grid.set_options(0b10, Some(71), true);
    let mut menu = |x| {
        grid.handle_mouse_down(x, 60, 2);
        grid.menu()
    };
    assert_eq!([menu(200), menu(400), menu(800), menu(5)], [Some(70), Some(71), None, None]);
}

#[test]
fn keys_walk_move_open_and_remove() {
    let mut grid = grid(6, 1000);
    grid.handle_key_down(KEY_RIGHT, 0, 0);
    grid.handle_key_down(KEY_DOWN, 0, 0);
    assert!(grid.handle_key_down(KEY_ENTER, 0, 0).fire_click);
    assert_eq!(grid.state_val(), 5);
    assert!(grid.handle_key_down(KEY_LEFT, 0, MOD_CTRL).fire_change);
    assert_eq!((grid.take_move(), grid.state_val()), (Some((5, 4)), 4));
    assert!(grid.handle_key_down(KEY_DELETE, 0, 0).fire_submit);
    grid.handle_key_down(KEY_HOME, 0, 0);
    assert!(!grid.handle_key_down(KEY_LEFT, 0, MOD_CTRL).fire_change);
}

#[test]
fn views_keep_their_top_and_symbols_everything() {
    // A tall view: the upper half red, the lower half blue.
    let tall: Vec<u32> = (0..4 * 8).map(|i| if i < 16 { 0xffff0000 } else { 0xff0000ff }).collect();
    assert!(scaled(&tall, (4, 8), (2, 2), true).iter().all(|&p| p == 0xffff0000));
    assert_eq!(scaled(&tall, (4, 8), (1, 2), false), [0xffff0000, 0xff0000ff]);
    // A wide one loses both sides alike.
    let wide: Vec<u32> = (0..8 * 2).map(|i| if (3..5).contains(&(i % 8)) { 0xff00ff00 } else { 0xffff0000 }).collect();
    assert_eq!(scaled(&wide, (8, 2), (2, 2), true), [0xff00ff00; 4]);
    // Transparent pixels do not darken the others, small pictures grow.
    assert_eq!(scaled(&[0xffffffff, 0], (2, 1), (1, 1), false), [0x7fffffff]);
    assert_eq!(scaled(&[1, 2], (2, 1), (4, 2), false).len(), 8);
    let mut square = vec![0xff123456; 400];
    round(&mut square, 20, 20, 8);
    assert_eq!((square[0], square[19], square[399] >> 24, square[210]), (0x123456, 0x123456, 0, 0xff123456));
}
