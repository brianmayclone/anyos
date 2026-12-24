//! Host test: rustc --test --edition=2021 tests/window_room.rs
#[path = "../libs/libanyui/src/window_room.rs"]
mod window_room;
use window_room::*;

#[test]
fn a_window_that_fits_is_left_alone() {
    assert_eq!(view((560, 580), (1024, 700)), (560, 580));
    assert_eq!(view((560, 580), (560, 580)), (560, 580));
}

#[test]
fn only_the_short_direction_scrolls() {
    // Too tall: the bar goes beside the content, which keeps its width.
    let small = view((400, 580), (512, 285));
    assert_eq!(small, (412, 285));
    assert_eq!(page(small, (400, 580)), (400, 580));
    // Too wide
    let small = view((900, 200), (512, 285));
    assert_eq!(small, (512, 212));
    assert_eq!(page(small, (900, 200)), (900, 200));
}

#[test]
fn both_directions_and_tiny_screens() {
    assert_eq!(view((560, 580), (512, 285)), (512, 285));
    assert_eq!(view((560, 580), (0, 0)), (1, 1));
    // The content fills a window that is larger in the other direction.
    assert_eq!(page((800, 200), (400, 300)), (788, 300));
}
