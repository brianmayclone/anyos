//! Keys that a text leaves to the application.
use crate::control::{Control, ControlBase, KEY_UP, MOD_ALT, MOD_CTRL, MOD_SHIFT};
use crate::text_editor::TextEditor;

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
