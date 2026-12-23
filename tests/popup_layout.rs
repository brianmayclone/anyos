//! rustc --edition 2021 --test tests/popup_layout.rs
#[path = "../libs/libanyui/src/popup_layout.rs"]
mod popup_layout;
use popup_layout::{place, reveal, room, Kind};

const WORK: (i32, i32, i32, i32) = (0, 25, 1024, 669);

#[test]
fn lists_open_below_then_above_then_over_their_control() {
    let area = room(WORK, (1024, 768), (504, 226, 418, 28), 16);
    assert_eq!(area, (16, 25, 992, 669));
    assert_eq!(place(area, (504, 226, 418, 28), (418, 200), Kind::List), (504, 254, 200));
    assert_eq!(place(area, (504, 600, 418, 28), (418, 200), Kind::List), (504, 400, 200));
    // The resolutions: too long for both sides, but not for the screen.
    assert_eq!(place(area, (504, 226, 418, 28), (418, 514), Kind::List), (504, 180, 514));
}

#[test]
fn long_lists_stay_on_the_screen_and_scroll() {
    for (screen, anchor) in [((1024, 768), 226), ((640, 480), 90), ((800, 600), 560)] {
        let work = (0, 25, screen.0, screen.1 - 99);
        let anchor = (300, anchor, 200, 28);
        let area = room(work, screen, anchor, 16);
        for kind in [Kind::Pointer, Kind::List, Kind::Suggestions] {
            let (x, y, h) = place(area, anchor, (260, 4000), kind);
            assert!(h > 28 && x >= 16 && y >= area.1, "{kind:?} {x} {y} {h}");
            assert!(y + h <= area.1 + area.3 && x + 260 <= screen.0 - 16);
        }
        let (_, y, h) = place(area, anchor, (260, 4000), Kind::Suggestions);
        assert!(y >= anchor.1 + anchor.3 || y + h <= anchor.1.max(area.1));
    }
}

#[test]
fn full_screen_programs_use_the_whole_screen() {
    let anchor = (1000, 740, 0, 0);
    let area = room(WORK, (1024, 768), anchor, 16);
    assert_eq!(area, (16, 16, 992, 736));
    assert_eq!(place(area, anchor, (150, 300), Kind::Pointer), (858, 452, 300));
}

#[test]
fn a_row_scrolls_into_view_with_the_least_movement() {
    assert_eq!(reveal(0, 100, 400, 60, 88), 0);
    assert_eq!(reveal(0, 100, 400, 90, 118), 18);
    assert_eq!(reveal(200, 100, 400, 30, 58), 30);
    assert_eq!(reveal(500, 100, 400, 380, 400), 300);
    assert_eq!(reveal(50, 400, 300, 0, 28), 0);
}
