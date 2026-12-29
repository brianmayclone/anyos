//! Keys that a text leaves to the application.
use crate::control::{Control, ControlBase, KEY_UP, MOD_ALT, MOD_CTRL, MOD_SHIFT};
use crate::text_editor::TextEditor;

#[test]
fn rich_text_ctrl_enter_only_submits_when_requested() {
    use crate::control::{ControlId, TextControlBase, EVENT_SUBMIT, KEY_ENTER};
    use crate::rich_text_editor::{RichTextEditor, OP_CAN_UNDO, OP_HAS_SELECTION, OP_SELECT_ALL};
    extern "C" fn submit(_: ControlId, _: u32, _: u64) {}

    let mut editor = RichTextEditor::new(TextControlBase::new(ControlBase::new(1, 0, 0, 0, 600, 102)));
    editor.set_plain("Reply");
    editor.set_cursor_to_end();
    let plain = editor.handle_key_down(KEY_ENTER, 13, MOD_CTRL);
    assert!(plain.fire_change && !plain.fire_submit);
    assert_eq!(editor.to_plain(0), "Reply\n");

    editor.set_event_callback(EVENT_SUBMIT, submit, 0);
    for modifiers in [0, MOD_SHIFT, MOD_CTRL | MOD_SHIFT, MOD_CTRL | MOD_ALT] {
        editor.set_plain("Reply");
        editor.set_cursor_to_end();
        let response = editor.handle_key_down(KEY_ENTER, 13, modifiers);
        assert!(response.fire_change && !response.fire_submit);
        assert_eq!(editor.to_plain(0), "Reply\n");
    }

    editor.set_html("<b>Reply</b>");
    editor.edit_op(OP_SELECT_ALL);
    let before = editor.to_html();
    for read_only in [false, true] {
        editor.read_only = read_only;
        let response = editor.handle_key_down(KEY_ENTER, 13, MOD_CTRL);
        assert_eq!(response.fire_submit, !read_only);
        assert!(response.consumed && !response.fire_change && !response.fire_click);
        assert_eq!(editor.to_html(), before);
        assert_eq!(editor.edit_op(OP_HAS_SELECTION), 1);
        assert_eq!(editor.edit_op(OP_CAN_UNDO), 0);
    }
}

#[test]
fn a_text_leaves_chosen_keys_alone() {
    let mut e = TextEditor::new(ControlBase::new(1, 0, 0, 0, 600, 102));
    e.set_text(b"one\ntwo");
    let press = |e: &mut TextEditor, code, sign: char, held| e.handle_key_down(code, sign as u32, held).consumed;
    assert!(press(&mut e, 0, 'd', MOD_CTRL));
    e.set_app_keys(Vec::from([[0, 'D' as u32, MOD_CTRL], [KEY_UP, 0, MOD_ALT], [0, ':' as u32, MOD_ALT]]));
    let before = e.get_text();
    assert!(!press(&mut e, 0, 'd', MOD_CTRL));
    assert!(!press(&mut e, KEY_UP, '\0', MOD_ALT));
    assert!(!press(&mut e, 0, ':', MOD_ALT | MOD_SHIFT));
    assert_eq!(e.get_text(), before);
    // Others are as they were.
    assert!(press(&mut e, KEY_UP, '\0', 0));
    assert!(press(&mut e, 0, 'd', 0));
}

#[test]
fn text_field_reserves_only_plain_and_reverse_tab_with_a_key_handler() {
    use crate::control::{ControlId, EVENT_KEY, KEY_TAB};
    extern "C" fn key(_: ControlId, _: u32, _: u64) {}

    let mut field = crate::field("abc");
    let tab = |field: &mut crate::textfield::TextField, modifiers| {
        field.handle_key_down(KEY_TAB, 9, modifiers).consumed
    };
    assert!(!tab(&mut field, 0));
    field.capture_tab = true;
    assert!(!tab(&mut field, 0));
    field.set_event_callback(EVENT_KEY, key, 0);
    assert!(tab(&mut field, 0));
    assert!(tab(&mut field, MOD_SHIFT));
    assert!(!tab(&mut field, MOD_CTRL));
    assert!(!tab(&mut field, MOD_CTRL | MOD_SHIFT));
    assert!(!tab(&mut field, MOD_ALT | MOD_SHIFT));
    field.capture_tab = false;
    assert!(!tab(&mut field, MOD_SHIFT));
    assert_eq!(field.text_base.text.as_slice(), b"abc");
}

#[test]
fn inserting_a_character_advances_the_caret_by_its_byte_length() {
    let mut field = crate::field("AZ");
    field.set_cursor_pos(1);
    for ch in "ö界🙂".chars() {
        assert!(field.insert_char(ch));
    }
    assert_eq!(field.text_base.text, "Aö界🙂Z".as_bytes());
    assert_eq!(field.selection(), (10, 10));
}

#[test]
fn inserting_a_character_matches_typing_over_a_utf8_selection() {
    for (ch, limit, read_only, expected) in [
        ('🙂', 6, false, Some("A🙂Z")),
        ('🙂', 5, false, None),
        ('界', 0, false, Some("A界Z")),
        (' ', 0, false, Some("A Z")),
        ('x', 0, true, None),
        ('\t', 0, false, None),
        ('\n', 0, false, None),
        ('\u{85}', 0, false, None),
    ] {
        let mut direct = crate::field("AöZ");
        let mut typed = crate::field("AöZ");
        for field in [&mut direct, &mut typed] {
            field.set_selection(3, 1);
            field.max_length = limit;
            field.read_only = read_only;
        }
        assert_eq!(direct.insert_char(ch), expected.is_some());
        assert_eq!(typed.handle_key_down(0, ch as u32, 0).fire_change, expected.is_some());
        let pos = if expected.is_some() { 1 + ch.len_utf8() } else { 1 };
        for field in [direct, typed] {
            assert_eq!(field.text_base.text, expected.unwrap_or("AöZ").as_bytes());
            assert_eq!(field.cursor_pos(), pos);
            assert_eq!(field.selection(), if expected.is_some() { (pos, pos) } else { (1, 3) });
        }
    }
}
