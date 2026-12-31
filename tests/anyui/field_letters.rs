//! Search field, combo box and field with suggestions take every letter.
use crate::autocomplete_textfield::AutoCompleteTextField;
use crate::combobox::ComboBox;
use crate::control::{Control, KEY_BACKSPACE, KEY_LEFT, KEY_RIGHT};
use crate::searchfield::SearchField;
use crate::textfield::one_line;

fn letters<C: Control>(mut field: C) {
    let kind = core::any::type_name::<C>();
    fn key<C: Control>(field: &mut C, code: u32, ch: char) { field.handle_key_down(code, ch as u32, 0); }
    fn text<C: Control>(field: &C) -> String { String::from_utf8(field.text_base().unwrap().text.clone()).unwrap() }
    for ch in "aüßá€ł".chars() {
        key(&mut field, 0, ch);
    }
    assert_eq!(text(&field), "aüßá€ł", "{kind}");
    key(&mut field, KEY_BACKSPACE, '\u{8}');
    key(&mut field, KEY_LEFT, '\0');
    key(&mut field, KEY_LEFT, '\0');
    key(&mut field, KEY_BACKSPACE, '\u{8}');
    assert_eq!(text(&field), "aüá€");
    key(&mut field, KEY_RIGHT, '\0');
    key(&mut field, 0, 'ñ');
    assert_eq!(text(&field), "aüáñ€");
}

#[test]
fn typed_and_removed_as_whole_letters() {
    letters(SearchField::new(crate::text_base("")));
    let mut combo = ComboBox::new(crate::text_base(""));
    combo.editable = true;
    letters(combo);
    letters(AutoCompleteTextField::new(crate::text_base("")));
}

#[test]
fn pasted_on_one_line() {
    assert_eq!(one_line("Größe\n5 €\t".as_bytes()), "Größe5 €");
    assert_eq!(one_line(&[0xff, b'a']), "");
}
