// SPDX-License-Identifier: MIT
//! The HTML renderer and text editor keep separate state on the same pane.

use std::cell::Cell;

#[path = "../../src/ui/preview/zoom.rs"]
mod zoom;

thread_local! {
    static TAB: Cell<Option<usize>> = const { Cell::new(None) };
    static HTML: Cell<[u16; 4]> = const { Cell::new([100; 4]) };
    static TEXT: Cell<[u32; 4]> = const { Cell::new([13; 4]) };
}

struct App {
    preview_pane: usize,
}

fn app() -> App {
    App { preview_pane: 1 }
}

mod msgview {
    pub fn active_pane() -> Option<usize> {
        super::TAB.get()
    }
}

mod html_view {
    use super::HTML;

    pub fn zoom(id: usize) -> u16 {
        HTML.get()[id]
    }

    pub fn set_zoom(id: usize, percent: u16) {
        let mut values = HTML.get();
        values[id] = percent;
        HTML.set(values);
    }
}

mod msgpane {
    pub fn set_font_size(id: usize, size: u32) {
        let mut values = super::TEXT.get();
        values[id] = size;
        super::TEXT.set(values);
    }
}

#[test]
fn preview_tabs_and_detached_window_keep_independent_zoom() {
    zoom::active(10);
    TAB.set(Some(2));
    zoom::active(-10);
    TAB.set(Some(0));
    zoom::active(10);
    zoom::active(10);
    zoom::adjust(3, -10);
    assert_eq!(HTML.get(), [120, 110, 90, 90]);
    assert_eq!(TEXT.get(), [15, 14, 11, 11]);
    assert_eq!(zoom::active(0), 100);
    TAB.set(Some(2));
    assert_eq!(zoom::active(10), 100);
    assert_eq!(HTML.get(), [100, 110, 100, 90]);
    assert_eq!(TEXT.get(), [13, 14, 13, 11]);
}

#[test]
fn limits_and_reset_apply_to_both_renderers() {
    for _ in 0..30 {
        zoom::adjust(3, 10);
        zoom::active(-10);
    }
    assert_eq!(HTML.get(), [100, 50, 100, 200]);
    assert_eq!(TEXT.get(), [13, 8, 13, 26]);
    zoom::adjust(3, 0);
    assert_eq!(HTML.get(), [100, 50, 100, 100]);
    assert_eq!(TEXT.get(), [13, 8, 13, 13]);
}

#[test]
fn shortcuts_require_the_complete_character_code() {
    for (key, delta) in [('+', 10), ('=', 10), ('-', -10), ('0', 0)] {
        assert_eq!(zoom::key(key as u32), Some(delta));
    }
    for key in [0x1002b, u32::MAX, 'w' as u32] {
        assert_eq!(zoom::key(key), None);
    }
}
