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

#[test]
fn notes_can_be_clicked_and_move_with_their_lines() {
    let mut e = TextEditor::new(ControlBase::new(1, 0, 0, 0, 600, 202));
    e.set_text(b"a\nfn b()\nc");
    e.set_notes(b"1 3 uses");
    let (width, height) = (e.char_width as i32, e.line_height as i32);
    let spot = |row: i32, column: i32| (e.gutter_width as i32 + 1 + column * width + width / 2, 1 + row * height + 2);
    let (inside, before, new) = (spot(1, 9), spot(1, 8), spot(2, 9));
    e.handle_mouse_down(inside.0, inside.1, 1);
    assert_eq!(e.take_clicked_note(), None);
    e.set_notes_clickable(true);
    e.handle_mouse_down(before.0, before.1, 1);
    assert_eq!(e.take_clicked_note(), None);
    e.handle_mouse_down(inside.0, inside.1, 1);
    assert!(e.handle_click(inside.0, inside.1, 1).fire_click);
    assert_eq!(e.take_clicked_note(), Some(1));
    // A new line above.
    e.set_cursor(0, 1);
    e.selection = None;
    e.insert_text_at_cursor(b"\n");
    assert_eq!((e.note_of(1), e.note_of(2)), (None, Some(&b"3 uses"[..])));
    e.handle_mouse_down(new.0, new.1, 1);
    assert_eq!(e.take_clicked_note(), Some(2));
}
