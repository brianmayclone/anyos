//! Two text editors with the same document.
use crate::control::{Control, ControlBase, MOD_CTRL};
use crate::text_editor::TextEditor;

fn editor(text: &str) -> TextEditor {
    let mut e = TextEditor::new(ControlBase::new(1, 0, 0, 0, 600, 102));
    e.set_text(text.as_bytes());
    e
}
fn text(e: &TextEditor) -> String {
    String::from_utf8(e.get_text()).unwrap()
}

#[test]
fn the_caret_stays_at_its_text() {
    let mut e = editor("one\ntwo\nthree");
    e.set_cursor(2, 2);
    assert!(e.follow_text(b"zero\none\ntwo\nthree"));
    assert_eq!(e.cursor(), (3, 2));
    e.follow_text(b"zero\none\ntwo\nXthree");
    assert_eq!(e.cursor(), (3, 3));
    e.follow_text(b"zero\none\ntwo\nXthrough");
    assert_eq!(e.cursor(), (3, 3));
    e.follow_text(b"three\n");
    assert_eq!(text(&e), "three\n");
    e.follow_text(b"");
    assert_eq!(e.cursor(), (0, 0));
    assert!(!e.follow_text(b""));
}

#[test]
fn it_ends_beside_a_character() {
    let mut e = editor("\u{fc}\u{e4}\u{f6}");
    e.set_cursor(0, 4);
    e.follow_text("\u{fc}\u{df}".as_bytes());
    assert!(text(&e).is_char_boundary(e.cursor().1));
    e.handle_key_down(0, 'x' as u32, 0);
    assert_eq!(text(&e).chars().count(), 3);
}

#[test]
fn the_visible_lines_stay_and_undo_works() {
    let all: Vec<String> = (0..100).map(|n| n.to_string()).collect();
    let before = all.join("\n");
    let mut e = editor(&before);
    e.set_cursor(50, 0);
    let place = e.caret_position();
    e.follow_text(format!("a\nb\n{before}").as_bytes());
    assert_eq!((e.cursor(), e.caret_position()), ((52, 0), place));
    // A change below moves nothing.
    e.follow_text(format!("a\nb\n{before}\nend").as_bytes());
    assert_eq!((e.cursor(), e.caret_position()), ((52, 0), place));
    e.handle_key_down(0, 'z' as u32, MOD_CTRL);
    e.handle_key_down(0, 'z' as u32, MOD_CTRL);
    assert_eq!(text(&e), before);
}
