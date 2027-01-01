//! Formatted text that can only be read is no trap for the keyboard.
use crate::control::*;
use crate::rich_text_editor::RichTextEditor;

fn reader(read_only: bool) -> RichTextEditor {
    let mut text = RichTextEditor::new(TextControlBase::new(ControlBase::new(1, 0, 0, 0, 300, 120)));
    text.set_html(&"<p>Paragraph</p>".repeat(60));
    text.read_only = read_only;
    text
}

#[test]
fn keys_leave_a_text_that_is_only_read() {
    let mut text = reader(true);
    for (key, sign) in [(KEY_TAB, 9), (KEY_ESCAPE, 27), (0, u32::from('a'))] {
        let answer = text.handle_key_down(key, sign, 0);
        assert!(!answer.consumed && !answer.fire_change);
    }
    let mut text = reader(false);
    let answer = text.handle_key_down(0, u32::from('a'), 0);
    assert!(answer.consumed && answer.fire_change);
}

#[test]
fn arrows_move_a_text_without_a_caret() {
    let mut text = reader(true);
    assert!(text.handle_key_down(KEY_DOWN, 0, 0).consumed);
    let first = text.scroll_y.get();
    assert!(first > 0);
    text.handle_key_down(KEY_DOWN, 0, 0);
    assert_eq!(text.scroll_y.get(), 2 * first);
    for _ in 0..3 {
        text.handle_key_down(KEY_UP, 0, 0);
    }
    assert_eq!(text.scroll_y.get(), 0);
}
