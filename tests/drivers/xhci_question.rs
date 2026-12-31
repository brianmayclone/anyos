// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/xhci_question.rs
#[path = "../../drivers/usb/xhci/question.rs"]
mod question;
use question::Question;

const PARTS: [u64; 3] = [0x1fd0, 0x1fe0, 0x1000]; // over the end of the ring

fn end(parts: &[u64], bytes: usize, events: &[(u64, u8, usize)]) -> Option<Result<usize, u8>> {
    let mut q = Question::new(parts, bytes);
    events.iter().for_each(|(entry, code, rest)| q.complete(*entry, *code, *rest));
    q.end()
}

#[test]
fn whole_and_short_answers_end_with_the_status() {
    assert_eq!(end(&PARTS, 64, &[(0x1000, 1, 0)]), Some(Ok(64)));
    assert_eq!(end(&PARTS, 64, &[(0x1fe0, 13, 46)]), None);
    assert_eq!(end(&PARTS, 64, &[(0x1fe0, 13, 46), (0x1000, 1, 0)]), Some(Ok(18)));
    assert_eq!(end(&[0x1000, 0x1010], 0, &[(0x1010, 1, 0)]), Some(Ok(0)));
}

#[test]
fn an_error_in_any_part_ends_it() {
    for entry in PARTS {
        assert_eq!(end(&PARTS, 8, &[(entry, 4, 8), (0x1000, 1, 0)]), Some(Err(4)));
    }
    // A stall after a short answer
    assert_eq!(end(&PARTS, 8, &[(0x1fe0, 13, 2), (0x1000, 6, 0)]), Some(Err(6)));
}

#[test]
fn reports_about_older_questions_do_not_count() {
    assert_eq!(end(&PARTS, 8, &[(0x1fc0, 1, 0), (0x1fc0, 4, 0)]), None);
}

#[test]
fn more_missing_than_asked_for_is_nothing() {
    assert_eq!(end(&PARTS, 8, &[(0x1fe0, 13, 0xff_ffff), (0x1000, 1, 0)]), Some(Ok(0)));
}

#[test]
fn an_error_is_cleared_once() {
    let mut q = Question::new(&PARTS, 8);
    assert_eq!(q.clear(), None);
    q.complete(PARTS[1], 6, 8);
    assert_eq!((q.clear(), q.clear()), (Some(6), None));
    assert_eq!(q.end(), Some(Err(6)));
}
