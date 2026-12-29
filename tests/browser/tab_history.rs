//! Surf's per-tab history and scroll positions, without the window system.
extern crate alloc;
extern crate self as libwebview;

#[path = "../../apps/surf/src/places.rs"]
mod places;
#[path = "../../apps/surf/src/tab/history.rs"]
mod history;
#[path = "../../libs/libwebview/src/url_privacy.rs"]
mod url_privacy;

use history::History;
use places::Places;

const A: &str = "https://example.test/a";
const B: &str = "https://example.test/b";
const C: &str = "https://example.test/c";
const CALLBACK: &str = "https://example.test/callback";
const RETURN: &str = "https://example.test/return?code=MARKER";

fn visit(h: &mut History, places: &mut Places, url: &str, top: i32) {
    h.update(url, false, places);
    places.show(h.current(), false, 0, 0);
    places.leave(Some(top));
}

fn go(h: &mut History, offset: isize, expected: &str) {
    let (pos, url) = h.destination(offset).expect("missing history destination");
    assert_eq!(url, expected);
    h.select(pos);
    assert_eq!(h.current(), Some(pos));
    assert_eq!(h.url(), Some(expected));
}

#[test]
fn a_fresh_callback_is_not_a_history_entry() {
    let (mut h, mut places) = (History::default(), Places::default());
    visit(&mut h, &mut places, CALLBACK, 120);
    assert_eq!(h.current(), None);
    assert_eq!(h.url(), None);
    assert_eq!(h.destination(-1), None);
    assert_eq!(h.destination(1), None);
    h.update(A, true, &mut places);
    assert_eq!(h.current(), Some(0));
    assert_eq!(h.url(), Some(A));
    assert_eq!(h.destination(-1), None);
}

#[test]
fn consecutive_callbacks_leave_back_and_forward_on_recorded_pages() {
    let (mut h, mut places) = (History::default(), Places::default());
    visit(&mut h, &mut places, A, 100);
    visit(&mut h, &mut places, B, 200);
    for callback in [CALLBACK, RETURN] {
        visit(&mut h, &mut places, callback, 500);
        assert_eq!(h.current(), None);
        assert_eq!(h.url(), None);
        assert_eq!(h.destination(-1), Some((1, B)));
        assert_eq!(h.destination(-2), Some((0, A)));
        assert_eq!(h.destination(1), None);
    }
    go(&mut h, -1, B);
    places.show(h.current(), true, 0, 10);
    assert_eq!(places.step(0, 900, 20), Some(200));
    assert_eq!(h.destination(1), None);
    go(&mut h, -1, A);
    go(&mut h, 1, B);
}

#[test]
fn replacing_a_callback_keeps_the_preceding_page() {
    let (mut h, mut places) = (History::default(), Places::default());
    visit(&mut h, &mut places, A, 100);
    visit(&mut h, &mut places, CALLBACK, 500);
    h.update(B, true, &mut places);
    assert_eq!(h.url(), Some(B));
    go(&mut h, -1, A);
    go(&mut h, 1, B);
    assert_eq!(h.destination(1), None);
}

#[test]
fn a_new_callback_after_back_discards_the_forward_branch() {
    let (mut h, mut places) = (History::default(), Places::default());
    visit(&mut h, &mut places, A, 100);
    visit(&mut h, &mut places, B, 200);
    go(&mut h, -1, A);
    visit(&mut h, &mut places, CALLBACK, 500);
    assert_eq!(h.destination(1), None);
    go(&mut h, -1, A);
    assert_eq!(h.destination(1), None);
    h.update(C, false, &mut places);
    places.show(h.current(), true, 0, 10);
    assert_eq!(places.step(0, 900, 20), None);
}

#[test]
fn replacing_the_middle_page_with_a_callback_preserves_both_neighbours_places() {
    let (mut h, mut places) = (History::default(), Places::default());
    visit(&mut h, &mut places, A, 100);
    visit(&mut h, &mut places, B, 200);
    visit(&mut h, &mut places, C, 300);
    go(&mut h, -1, B);
    h.update(RETURN, true, &mut places);
    assert_eq!(h.current(), None);
    assert_eq!(h.url(), None);
    assert_eq!(h.destination(-1), Some((0, A)));
    assert_eq!(h.destination(0), None);
    assert_eq!(h.destination(1), Some((1, C)));
    places.show(h.current(), false, 0, 0);
    places.leave(Some(500));
    go(&mut h, 1, C);
    places.show(h.current(), true, 0, 10);
    assert_eq!(places.step(0, 900, 20), Some(300));
    go(&mut h, -1, A);
    places.show(h.current(), true, 0, 30);
    assert_eq!(places.step(0, 900, 40), Some(100));
    go(&mut h, 1, C);
    assert_eq!(h.destination(1), None);
}

#[test]
fn replacing_a_callback_between_visits_keeps_the_forward_place() {
    let (mut h, mut places) = (History::default(), Places::default());
    visit(&mut h, &mut places, A, 100);
    visit(&mut h, &mut places, B, 200);
    visit(&mut h, &mut places, C, 300);
    go(&mut h, -1, B);
    h.update(CALLBACK, true, &mut places);
    h.update(RETURN, true, &mut places);
    h.update(B, true, &mut places);
    assert_eq!(h.url(), Some(B));
    assert_eq!(h.destination(-1), Some((0, A)));
    places.show(h.current(), true, 0, 10);
    assert_eq!(places.step(0, 900, 20), None);
    go(&mut h, 1, C);
    places.show(h.current(), true, 0, 30);
    assert_eq!(places.step(0, 900, 40), Some(300));
}

#[test]
fn dismissing_a_failed_back_keeps_the_private_page_between_visits() {
    let (mut h, mut places) = (History::default(), Places::default());
    visit(&mut h, &mut places, A, 130);
    visit(&mut h, &mut places, CALLBACK, 0);
    h.begin_traversal(h.destination(-1).unwrap().0);
    assert_eq!(h.current(), None);
    assert_eq!(h.traversal(), Some(0));
    h.cancel_traversal();
    assert_eq!(h.destination(-1), Some((0, A)));
    assert_eq!(h.destination(1), None);
    h.begin_traversal(0);
    h.record(A, true, &mut places);
    assert_eq!(h.traversal(), None);
    assert_eq!(h.current(), Some(0));
    places.show(h.current(), true, 0, 10);
    assert_eq!(places.step(0, 900, 20), Some(130));
}

#[test]
fn a_redirect_on_retry_replaces_only_the_requested_visit() {
    let (mut h, mut places) = (History::default(), Places::default());
    visit(&mut h, &mut places, A, 100);
    visit(&mut h, &mut places, B, 200);
    h.begin_traversal(0);
    assert_eq!(h.url(), Some(B));
    h.record(C, true, &mut places);
    assert_eq!(h.url(), Some(C));
    go(&mut h, 1, B);
    h.begin_traversal(0);
    h.update(A, false, &mut places);
    assert_eq!(h.traversal(), None);
    go(&mut h, -1, B);
    go(&mut h, -1, C);
}

#[test]
fn rapid_back_clicks_move_from_the_pending_target_without_committing_it() {
    let (mut h, mut places) = (History::default(), Places::default());
    for url in [A, B, C] {
        visit(&mut h, &mut places, url, 0);
    }
    h.begin_traversal(h.destination(-1).unwrap().0);
    assert_eq!(h.destination(-1), Some((0, A)));
    assert_eq!(h.destination(1), Some((2, C)));
    h.begin_traversal(h.destination(-1).unwrap().0);
    assert_eq!(h.url(), Some(C));
    h.record(A, true, &mut places);
    assert_eq!(h.url(), Some(A));
    go(&mut h, 1, B);
    go(&mut h, 1, C);
}
