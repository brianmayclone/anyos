//! Pinned tabs stay in view while the others scroll.
use crate::control::{Control, ControlBase, TextControlBase, EVENT_SUBMIT};
use crate::tabbar::TabBar;

fn bar(tabs: usize) -> TabBar {
    let names: Vec<String> = (0..tabs).map(|n| format!("t{n}")).collect();
    let mut bar = TabBar::new(TextControlBase::new(ControlBase::new(1, 0, 0, 0, 500, 38)));
    bar.set_text(names.join("|").as_bytes());
    extern "C" fn nothing(_: u32, _: u32, _: u64) {}
    bar.set_event_callback(EVENT_SUBMIT, nothing, 0);
    bar
}

/// The tabs from left to right.
fn seen(bar: &mut TabBar) -> Vec<usize> {
    let mut all: Vec<usize> = (0..500)
        .filter_map(|x| {
            bar.handle_mouse_down(x, 19, 1);
            bar.pressed_tab()
        })
        .collect();
    all.dedup();
    all
}

#[test]
fn pinned_tabs_do_not_scroll_away() {
    let mut bar = bar(12);
    assert_eq!(seen(&mut bar), [0, 1, 2, 3, 4]);
    bar.set_state(9);
    assert_eq!(seen(&mut bar), [5, 6, 7, 8, 9]);
    bar.set_pinned(2, None);
    bar.set_state(11);
    assert_eq!(seen(&mut bar), [0, 1, 9, 10, 11]);
    bar.set_state(4);
    assert_eq!(seen(&mut bar), [0, 1, 4, 5, 6]);
    bar.set_state(1);
    assert_eq!(seen(&mut bar), [0, 1, 4, 5, 6]);
    bar.set_state(2);
    assert_eq!(seen(&mut bar), [0, 1, 2, 3, 4]);
    // With many of them, the others can still be reached.
    bar.set_pinned(8, None);
    bar.set_state(10);
    assert_eq!(seen(&mut bar), [0, 1, 2, 3, 10]);
}

#[test]
fn buttons_of_the_mouse_on_tabs() {
    let mut bar = bar(3);
    bar.base_mut().context_menu = Some(7);
    bar.set_pinned(1, Some(8));
    let mut press = |x: i32, button: u32| {
        bar.handle_mouse_down(x, 19, button);
        let menu = bar.menu();
        let response = bar.handle_click(x, 19, 0);
        (menu, response.fire_submit, bar.base().state)
    };
    // A pinned tab has its own menu and the middle button leaves it.
    assert_eq!(press(30, 1), (Some(8), false, 0));
    assert_eq!(press(190, 1), (Some(7), false, 1));
    assert_eq!(press(30, 4), (Some(8), false, 1));
    assert_eq!(press(190, 4), (Some(7), true, 1));
    assert_eq!(press(499, 1).0, None);
}

#[test]
fn a_pin_is_drawn() {
    let _theme = crate::keep_theme();
    let mut bar = bar(3);
    let mut paint = |pinned| {
        bar.set_pinned(pinned, None);
        let mut pixels = vec![0u32; 500 * 38];
        bar.render(&crate::draw::Surface(pixels.as_mut_ptr(), 500, 38), 0, 0);
        pixels
    };
    assert!(paint(0) != paint(1));
    assert!(paint(1) != paint(2));
}

/// A turning ring changes nothing outside the part that is painted again.
#[test]
fn a_busy_tab_repaints_only_its_ring() {
    let _theme = crate::keep_theme();
    for scale in [100, 125, 150, 200] {
        unsafe { crate::theme::test_scale(scale) };
        let mut bar = bar(3);
        assert!(!bar.advance_motion(0).active);
        bar.set_busy(1, true);
        assert!(bar.base().dirty && bar.advance_motion(64).active);
        let mut paint = |bar: &TabBar| {
            let mut pixels = vec![0xffffffff_u32; 1000 * 80];
            bar.render(&crate::draw::Surface(pixels.as_mut_ptr(), 1000, 80), 0, 0);
            pixels
        };
        let first = paint(&bar);
        assert!(bar.busy.changed_part().is_none());
        assert!(!bar.advance_motion(480).changed);
        let (x, y, w, h) = bar.busy.changed_part().unwrap();
        let (x0, y0) = (x as u32 * scale / 100, y as u32 * scale / 100);
        let (x1, y1) = ((x as u32 + w) * scale / 100, (y as u32 + h) * scale / 100);
        let second = paint(&bar);
        let changed: Vec<_> = (0..first.len() as u32).filter(|i| first[*i as usize] != second[*i as usize]).collect();
        assert!(changed.len() > 20, "{} at {scale}", changed.len());
        assert!(changed.iter().all(|i| (x0..x1).contains(&(i % 1000)) && (y0..y1).contains(&(i / 1000))), "at {scale}");
        // Beside the text there is no further movement.
        bar.set_busy(1, false);
        assert!(!bar.advance_motion(500).active);
    }
    unsafe { crate::theme::test_scale(100) };
}
