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

#[test]
fn a_page_in_the_middle_scrolls_instead_of_the_window() {
    // The print dialog at 200 % on 1024 x 768
    let wanted = (460, 392);
    let small = view(wanted, (512, 256));
    assert_eq!(small, (472, 256));
    let least = elastic(wanted, 56);
    assert_eq!(page(small, least), small);
    // Too little is left for the page: the window scrolls after all.
    let tiny = view(wanted, (512, 120));
    assert_eq!(page(tiny, elastic(wanted, 56)), (460, 152));
    // Never larger than the program asked for
    assert_eq!(elastic((300, 100), 80), (300, 100));
}

#[test]
fn moving_a_window_preserves_the_physical_content_origin_convention() {
    for title in [0, 28, 35, 42, 56] {
        let reply = Origin::Content(-30, 12 + title);
        let moved = Origin::Frame(-30, 12);
        assert_eq!(moved.content(title), reply.content(title));
        assert_eq!(moved.reported(), (-30, 12));
        assert_eq!(reply.reported(), (-30, 12 + title));
    }
}
