//! Suggestions: matching words, rows below the pointer and the height.
use crate::control::*;
use crate::suggestion_list::{found, SuggestionList, NONE};

#[test]
fn typed_words_are_found_at_the_start_of_words() {
    let parts = |text: &str, typed| found(text, typed).into_iter().map(|part| text[part].to_string()).collect::<Vec<_>>();
    assert_eq!(parts("Wetter in Köln, Wetterkarte", "wetter kö"), ["Wetter", "Kö", "Wetter"]);
    assert_eq!(parts("ÄRZTE am Markt", "är ärz"), ["ÄRZ"]);
    assert_eq!(parts("www.example.org", "ex"), ["ex"]);
    assert!(parts("Swetter", "wetter").is_empty() && parts("we", "wetter").is_empty() && parts("a", "").is_empty());
}

#[test]
fn rows_follow_the_text_and_the_pointer() {
    let mut list = SuggestionList::new(TextControlBase::new(ControlBase::new(1, 0, 0, 0, 400, 0)));
    list.set_text("we\nsearch\u{1f}wetter\u{1f}\nworld\u{1f}Wetter\u{1f}example.org".as_bytes());
    assert_eq!(list.base().h, 84);
    list.handle_mouse_move(100, 40);
    assert_eq!(list.state_val(), 1);
    assert!(list.handle_click(100, 10, 1).fire_click && list.state_val() == 0);
    assert!(!list.handle_click(5, 10, 1).fire_click && list.state_val() == NONE);
    list.set_text(b"we");
    assert_eq!((list.base().h, list.state_val()), (24, NONE));
}
