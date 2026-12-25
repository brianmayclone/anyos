//! Notes behind the text of a line.
use crate::control::{Control, ControlBase};
use crate::text_editor::TextEditor;

#[test]
fn a_note_goes_with_its_text() {
    let mut e = TextEditor::new(ControlBase::new(1, 0, 0, 0, 600, 102));
    e.set_text(b"int a = 1;\nint b;");
    e.set_notes(b"0 a = 1\n1 b = two words\n9 nowhere\nwrong");
    assert_eq!(e.note_of(0), Some(&b"a = 1"[..]));
    assert_eq!(e.note_of(1), Some(&b"b = two words"[..]));
    assert_eq!(e.note_of(9), None);
    e.set_cursor(0, 0);
    e.handle_key_down(0, 'x' as u32, 0);
    assert_eq!(e.note_of(0), None);
    assert!(e.note_of(1).is_some());
    e.set_notes(b"");
    assert_eq!(e.note_of(1), None);
}
