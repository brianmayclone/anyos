//! Folding everything, choosing a range and marks of changed lines.
use crate::control::{Control, ControlBase};
use crate::text_editor::TextEditor;

const TEXT: &[u8] = b"int f() {\n    if (a) {\n        b;\n    }\n}\nint c;\nint g() {\n    d;\n}";

fn editor() -> TextEditor {
    let mut e = TextEditor::new(ControlBase::new(1, 0, 0, 0, 600, 300));
    e.set_text(TEXT);
    e
}

#[test]
fn all_blocks_fold_and_open() {
    let mut e = editor();
    e.set_cursor(2, 8);
    e.fold_all(true);
    assert_eq!(e.visible_line_count(), 3);
    // The caret does not stay in a hidden line.
    assert_eq!(e.cursor().0, 0);
    e.fold_all(false);
    assert_eq!(e.visible_line_count(), 9);
}

#[test]
fn a_range_is_selected_and_seen() {
    let mut e = editor();
    e.fold_all(true);
    e.select((1, 4), (3, 5));
    assert_eq!(e.selected_range(), [1, 4, 3, 5]);
    assert_eq!(e.cursor(), (3, 5));
    assert_eq!(e.visible_line_count(), 7);
    // Places outside the text become its end.
    e.select((50, 1), (50, 90));
    assert_eq!(e.selected_range(), [8, 1, 8, 1]);
    e.handle_key_down(0, 'x' as u32, 0);
    assert_eq!(e.selected_range(), [8, 2, 8, 2]);
}

#[test]
fn marks_are_drawn_for_any_line() {
    let mut e = editor();
    e.overview = true;
    let mut pixels = vec![0u32; 600 * 300];
    let surface = crate::draw::Surface(pixels.as_mut_ptr(), 600, 300);
    e.render(&surface, 0, 0);
    let plain = pixels.clone();
    e.set_changes(vec![(0, 1), (3, 2), (8, 3), (4000, 1)]);
    let surface = crate::draw::Surface(pixels.as_mut_ptr(), 600, 300);
    e.render(&surface, 0, 0);
    assert!(plain != pixels);
}

#[test]
fn a_jump_leaves_no_selection_behind() {
    let mut e = editor();
    e.select((1, 4), (3, 5));
    e.set_cursor(5, 0);
    e.handle_key_down(0, 'x' as u32, 0);
    assert_eq!(e.visible_line_count(), 9);
    assert_eq!(e.selected_range(), [5, 1, 5, 1]);
}
