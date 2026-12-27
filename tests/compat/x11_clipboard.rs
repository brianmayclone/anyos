//! Run with rustc --edition 2021 --test tests/compat/x11_clipboard.rs.
extern crate alloc;
#[path = "../../bin/lxegui/src/x11/clipboard/transfer.rs"]
mod transfer;
use transfer::*;
const ALL: Offer = Offer {
    text: true,
    html: true,
    secret: false,
};
fn text(t: &str, h: &str) -> Next {
    Next::Done(Some(Content {
        text: t.into(),
        html: h.into(),
        secret: false,
    }))
}
#[test]
fn text_and_formatting() {
    let mut t = Transfer::new(0);
    assert_eq!(t.offered(ALL, 1), Next::Ask(Format::Text));
    assert_eq!(t.received(b"a", 2), Next::Ask(Format::Html));
    assert_eq!(t.received(b"<b>a", 3), text("a", "<b>a"));
}
#[test]
fn parts() {
    let mut t = Transfer::new(0);
    t.offered(Offer { html: false, ..ALL }, 1);
    t.parts_follow(2);
    assert_eq!(t.received(b"a", 3), Next::Wait);
    assert_eq!(t.received(b"b", 4), Next::Wait);
    assert_eq!(t.received(b"", 5), text("ab", ""));
}
#[test]
fn ends_within_parts() {
    let mut t = Transfer::new(0);
    t.offered(ALL, 1);
    t.parts_follow(2);
    t.received(b"a", 3);
    assert_eq!(t.failed(4), Next::Done(None));
    let mut t = Transfer::new(0);
    t.offered(ALL, 1);
    t.received(b"a", 2);
    t.parts_follow(3);
    t.received(b"<", 4);
    assert_eq!(t.failed(5), text("a", ""));
}
#[test]
fn never_answers() {
    let mut t = Transfer::new(u32::MAX - 5);
    assert_eq!(t.tick(100), Next::Wait);
    assert_eq!(t.tick(2000), Next::Done(None));
}
#[test]
fn drips() {
    let mut t = Transfer::new(0);
    t.offered(ALL, 0);
    t.parts_follow(0);
    let mut n = 0;
    while t.tick(n) == Next::Wait {
        t.received(b"x", n);
        n += 500;
        assert!(n < 20000)
    }
    assert_eq!(n, 10000);
}
#[test]
fn too_much() {
    let mut t = Transfer::new(0);
    t.offered(ALL, 1);
    assert_eq!(t.received(&vec![0; TEXT_BYTES + 1], 2), Next::Done(None));
    let mut t = Transfer::new(0);
    t.offered(ALL, 1);
    t.received(b"a", 2);
    assert_eq!(t.received(&vec![0; HTML_BYTES + 1], 3), text("a", ""));
}
#[test]
fn empty_or_no_text() {
    let mut t = Transfer::new(0);
    assert_eq!(t.offered(Offer::default(), 1), Next::Done(None));
    let mut t = Transfer::new(0);
    t.offered(ALL, 1);
    assert_eq!(t.received(b"", 2), Next::Done(None));
}
#[test]
fn secret_stays_marked() {
    let mut t = Transfer::new(0);
    t.offered(
        Offer {
            secret: true,
            html: false,
            text: true,
        },
        1,
    );
    assert!(matches!(
        t.received(b"p", 2),
        Next::Done(Some(Content { secret: true, .. }))
    ));
}

#[test]
fn only_the_used_program_may_copy() {
    let mut a = Attention::default();
    assert!(!a.trusted(0));
    a.input(100);
    assert!(a.trusted(3000) && !a.trusted(3100));
    // A click in a menu closes it, and the main window gets the focus back.
    a.input(5000);
    a.focus(false, 5010);
    assert!(a.trusted(5100));
    a.focus(true, 5020);
    assert!(a.trusted(6000));
    // The user went to another program.
    a.focus(false, 6000);
    assert!(!a.trusted(6500));
}
