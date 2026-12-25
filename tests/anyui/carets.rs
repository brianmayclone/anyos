//! Several carets in the text editor.
use crate::control::{Control, ControlBase, ControlKind, KEY_BACKSPACE, KEY_DELETE, KEY_DOWN, KEY_ENTER, KEY_ESCAPE, KEY_RIGHT, KEY_TAB, KEY_UP, MOD_ALT, MOD_CTRL, MOD_SHIFT};
use crate::text_carets::CaretCommand::{All, Below, Next};
use crate::text_editor::TextEditor;

fn editor(text: &str) -> TextEditor {
    let mut e = TextEditor::new(ControlBase::new(1, 0, 0, 0, 600, 400));
    e.char_width = 8;
    e.set_text(text.as_bytes());
    e
}
fn text(e: &TextEditor) -> String {
    String::from_utf8(e.get_text()).unwrap()
}
fn write(e: &mut TextEditor, s: &str) {
    for c in s.chars() {
        e.handle_key_down(0, c as u32, 0);
    }
}
fn key(e: &mut TextEditor, code: u32, modifiers: u32) {
    e.handle_key_down(code, 0, modifiers);
}
fn ctrl(e: &mut TextEditor, c: char) {
    e.handle_key_down(0, c as u32, MOD_CTRL);
}
/// The pixel of a place, for lines without tabs.
fn at(e: &TextEditor, row: i32, col: i32) -> (i32, i32) {
    let (x, _) = e.caret_position();
    let left = x - e.cursor().1 as i32 * 8;
    (left + col * 8, 1 + row * e.line_height as i32 + 3)
}
fn mouse(e: &mut TextEditor, from: (i32, i32), to: (i32, i32), modifiers: u32) {
    let (a, b) = (at(e, from.0, from.1), at(e, to.0, to.1));
    crate::state().last_modifiers = modifiers;
    e.handle_mouse_down(a.0, a.1, 1);
    e.handle_mouse_move(b.0, b.1);
    e.handle_mouse_up(b.0, b.1, 1);
    crate::state().last_modifiers = 0;
}

#[test]
fn carets_below_each_other_write_and_delete() {
    let mut e = editor("one\ntwo\nx\nfour");
    e.set_cursor(0, 3);
    assert_eq!(e.add_carets(Below), 2);
    e.add_carets(Below);
    assert_eq!(e.add_carets(Below), 4);
    // The short line does not change the column.
    assert_eq!(e.cursor(), (3, 3));
    write(&mut e, "ab");
    assert_eq!(text(&e), "oneab\ntwoab\nxab\nfouabr");
    key(&mut e, KEY_BACKSPACE, 0);
    assert_eq!(text(&e), "onea\ntwoa\nxa\nfouar");
    key(&mut e, KEY_ENTER, 0);
    assert_eq!(text(&e), "onea\n\ntwoa\n\nxa\n\nfoua\nr");
    ctrl(&mut e, 'z');
    ctrl(&mut e, 'z');
    ctrl(&mut e, 'z');
    assert_eq!(text(&e), "one\ntwo\nx\nfour");
    // All carets are back after undoing.
    write(&mut e, "!");
    assert_eq!(text(&e), "one!\ntwo!\nx!\nfou!r");
    key(&mut e, KEY_ESCAPE, 0);
    write(&mut e, "?");
    assert_eq!(text(&e), "one!\ntwo!\nx!\nfou!?r");
}

#[test]
fn the_keys_add_carets_and_take_them_back() {
    let mut e = editor("a\nb\nc");
    let both = MOD_ALT | MOD_SHIFT;
    key(&mut e, KEY_DOWN, both);
    key(&mut e, KEY_DOWN, both);
    key(&mut e, KEY_UP, both);
    write(&mut e, "-");
    assert_eq!(text(&e), "-a\n-b\nc");
}

#[test]
fn several_carets_in_one_line() {
    let mut e = editor("f(i, i, i);\nint i;");
    e.set_cursor(0, 2);
    assert_eq!(e.add_carets(Next), 1);
    assert_eq!(e.add_carets(Next), 2);
    // Only whole names: not the i of int.
    assert_eq!(e.add_carets(All), 4);
    write(&mut e, "row");
    assert_eq!(text(&e), "f(row, row, row);\nint row;");
    key(&mut e, KEY_BACKSPACE, MOD_CTRL);
    assert_eq!(text(&e), "f(, , );\nint ;");
    key(&mut e, KEY_DELETE, 0);
    assert_eq!(text(&e), "f( ) \nint ".replace("( ) ", "(  ;"));
}

#[test]
fn undoing_selects_nothing() {
    let mut e = editor("a a");
    e.add_carets(All);
    write(&mut e, "b");
    ctrl(&mut e, 'z');
    write(&mut e, "c");
    assert_eq!(text(&e), "ac ac");
}

#[test]
fn the_next_match_goes_around() {
    let mut e = editor("ab ab ab");
    e.set_cursor(0, 7);
    e.add_carets(Next);
    e.add_carets(Next);
    write(&mut e, "x");
    assert_eq!(text(&e), "x ab x");
    // There is no further one.
    let mut e = editor("ab");
    e.add_carets(Next);
    assert_eq!(e.add_carets(Next), 1);
}

#[test]
fn a_box_with_the_mouse() {
    let mut e = editor("aa11\nbb22\nc\ndd33");
    mouse(&mut e, (0, 2), (3, 4), MOD_ALT);
    ctrl(&mut e, 'c');
    assert_eq!(crate::compositor::clipboard_get().unwrap(), b"11\n22\n33");
    write(&mut e, "z");
    assert_eq!(text(&e), "aaz\nbbz\nc\nddz");
    // As many lines as carets: each gets its own.
    ctrl(&mut e, 'v');
    assert_eq!(text(&e), "aaz11\nbbz22\nc\nddz33");
}

#[test]
fn alt_and_click_adds_or_takes_away() {
    let mut e = editor("abc\nabc\nabc");
    mouse(&mut e, (1, 1), (1, 1), MOD_ALT);
    mouse(&mut e, (2, 2), (2, 2), MOD_ALT);
    mouse(&mut e, (1, 1), (1, 1), MOD_ALT);
    write(&mut e, "-");
    assert_eq!(text(&e), "-abc\nabc\nab-c");
    mouse(&mut e, (0, 0), (0, 0), 0);
    write(&mut e, "+");
    assert_eq!(text(&e), "+-abc\nabc\nab-c");
}

#[test]
fn a_selection_stays_when_the_mouse_moves_without_a_button() {
    let mut e = editor("one two");
    mouse(&mut e, (0, 0), (0, 3), 0);
    let p = at(&e, 0, 6);
    e.handle_mouse_move(p.0, p.1);
    assert_eq!(e.extract_selected_text().unwrap(), b"one");
}

#[test]
fn carets_that_meet_become_one() {
    let mut e = editor("abc\nabc");
    e.add_carets(Below);
    key(&mut e, crate::control::KEY_END, MOD_CTRL);
    write(&mut e, "x");
    assert_eq!(text(&e), "abc\nabcx");
    let mut e = editor("abcd");
    mouse(&mut e, (0, 2), (0, 2), MOD_ALT);
    key(&mut e, KEY_RIGHT, MOD_SHIFT);
    key(&mut e, KEY_RIGHT, MOD_SHIFT);
    key(&mut e, KEY_DELETE, 0);
    assert_eq!(text(&e), "");
}

#[test]
fn a_suggestion_goes_to_every_caret() {
    let mut e = editor("pri\npri\nno");
    e.set_cursor(0, 3);
    e.add_carets(Below);
    e.add_carets(Below);
    e.set_cursor(0, 3);
    e.add_carets(Below);
    e.replace_range((1, 0), (1, 3), b"println");
    assert_eq!(text(&e), "println\nprintln\nno");
    write(&mut e, "!");
    assert_eq!(text(&e), "println!\nprintln!\nno");
}

#[test]
fn tab_moves_a_line_back_once() {
    let mut e = editor("        a b");
    e.set_cursor(0, 9);
    mouse(&mut e, (0, 11), (0, 11), MOD_ALT);
    key(&mut e, KEY_TAB, MOD_SHIFT);
    assert_eq!(text(&e), "    a b");
    write(&mut e, "-");
    assert_eq!(text(&e), "    a- b-");
}

#[test]
fn many_carets_are_fast() {
    let mut e = editor(&"value = value + 1\n".repeat(5000));
    let start = std::time::Instant::now();
    assert_eq!(e.add_carets(All), 10_000);
    write(&mut e, "x");
    assert!(text(&e).starts_with("x = x + 1\nx = x"));
    assert!(start.elapsed().as_secs() < 3, "{:?}", start.elapsed());
}
