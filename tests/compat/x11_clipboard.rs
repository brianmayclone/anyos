//! Run with rustc --edition 2021 --test tests/compat/x11_clipboard.rs.
extern crate alloc;
#[path = "../../bin/lxegui/src/x11/clipboard/transfer.rs"]
mod transfer;
use transfer::*;
#[path = "../../libs/stdlib/src/ui/clipboard.rs"]
mod clipboard;

#[test]
fn desktop_read_retries_only_saturated_buffers_and_keeps_the_final_marker() {
    assert_eq!(clipboard::TEXT_BYTES, TEXT_BYTES);
    assert_eq!(clipboard::URI_BYTES, 65536);
    assert_eq!(clipboard::SECRET, 3);
    for size in [0, 65535, 65536, 65537, 204800, TEXT_BYTES] {
        let mut calls = 0;
        let (data, mark) = clipboard::read_text(|buf| {
            calls += 1;
            let n = size.min(buf.len());
            buf[..n].fill(calls);
            (n as u32, calls)
        });
        assert_eq!(calls, if size >= 65536 { 2 } else { 1 });
        assert_eq!(mark, calls);
        assert_eq!(data.len(), size);
        assert!(data.iter().all(|&b| b == calls));
    }
}

#[test]
fn desktop_replacement_does_not_mix_a_prefix_with_new_data() {
    let (data, mark) = clipboard::read_text(|buf| {
        if buf.len() < TEXT_BYTES {
            buf.fill(42);
            (buf.len() as u32, true)
        } else {
            buf[..3].copy_from_slice(b"new");
            (3, false)
        }
    });
    assert_eq!(data, b"new");
    assert!(!mark);
}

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
fn large_utf8_text_survives_whole_and_incremental_transfers() {
    let mut sample = "x".repeat(64 * 1024 - 1);
    sample.push('🐧'); // Across the old limit and a part boundary.
    sample.push_str(&"y".repeat(200 * 1024 - sample.len() - 1));
    sample.push('!');
    for in_parts in [false, true] {
        let mut t = Transfer::new(0);
        assert_eq!(t.offered(ALL, 1), Next::Ask(Format::Text));
        if in_parts {
            t.parts_follow(2);
            for chunk in sample.as_bytes().chunks(32 * 1024) {
                assert_eq!(t.received(chunk, 3), Next::Wait);
            }
            assert_eq!(t.received(b"", 4), Next::Ask(Format::Html));
        } else {
            assert_eq!(t.received(sample.as_bytes(), 2), Next::Ask(Format::Html));
        }
        let Next::Done(Some(content)) = t.received(b"<p>...</p>", 5) else {
            panic!("missing completed transfer");
        };
        assert!(content.text == sample.as_bytes());
        assert_eq!(content.html, b"<p>...</p>");
    }
}
#[test]
fn incremental_text_rejects_empty_and_overflow_without_publishing_a_prefix() {
    let mut t = Transfer::new(0);
    t.offered(ALL, 1);
    t.parts_follow(2);
    assert_eq!(t.received(b"", 3), Next::Done(None));

    let chunk = vec![b'x'; 64 * 1024];
    for overflow in [false, true] {
        let mut t = Transfer::new(0);
        t.offered(Offer { html: false, ..ALL }, 1);
        t.parts_follow(2);
        for i in 0..16 {
            assert_eq!(t.received(&chunk, 3 + i), Next::Wait);
        }
        if overflow {
            assert_eq!(t.received(b"!", 20), Next::TextTooLarge);
        } else {
            let Next::Done(Some(content)) = t.received(b"", 20) else {
                panic!("exactly one MiB must fit");
            };
            assert_eq!(content.text.len(), 1024 * 1024);
            assert!(content.text.iter().all(|&b| b == b'x'));
        }
    }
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
    assert_eq!(t.received(&vec![0; TEXT_BYTES + 1], 2), Next::TextTooLarge);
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
