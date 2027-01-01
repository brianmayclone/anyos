//! The book on the stand in the hall of the old castle.

use anyos_std::i18n::t;

use crate::state::GameState;

pub const TITLE: &str = "The Castle above the Sunflowers";
pub const STORY: [&str; 6] = [
    "Once upon a time there was a lord of a castle named Andreas. Other lords collected gold. He collected things that blinked and hummed, and he could repair anything. Almost anything.",
    "One day the shoes of his son Florian fell apart. “No problem,” said the lord of the castle, and he fetched the bomb glue. No sooner were they glued than the shoes began to smoke. When the smoke had cleared, everybody had a look. And lo and behold: they held. Somehow. A little bit.",
    "At his side reigned the queen. All over the land she had another name, but the lord of the castle only ever called her Bella, and so that is what it says here. He was the boss. She decided.",
    "In spite of the shoes Florian went on growing, so much that the doors were built higher for him. His brother Christian was so fond of the kitchen that his armour was forged wider. The smith asked for twice the iron, and Christian found that it had been worth every bite.",
    "One day the lord of the castle showed Christian one of the blinking boxes. “Give it a try,” he said. Christian gave it a try. He has not stopped to this day.",
    "And in the evening, when the lantern at the lake is lit, two of them are missing. Then Andreas and Christian are out fishing.",
];

/// Begin to read.
pub fn open(s: &mut GameState) {
    s.tome = Some(0);
    crate::input::release_mouse(s);
    crate::reader::open(s);
}

pub fn close(s: &mut GameState) {
    s.tome = None;
    crate::input::capture_mouse(s);
}

/// Turn over. Nobody falls out at the ends of the book.
pub fn turn(s: &mut GameState, on: bool) {
    let all = crate::ui::tome::spreads(s.canvas_w as i32, s.canvas_h as i32);
    let Some(at) = s.tome else { return };
    let next = if on { (at + 1).min(all - 1) } else { at.saturating_sub(1) };
    if next != at {
        s.tome = Some(next);
        crate::reader::turned(s, next);
    }
}

pub fn key(s: &mut GameState, key: u32, ch: u32) {
    use libanyui_client::{KEY_DOWN, KEY_ESCAPE, KEY_LEFT, KEY_RIGHT, KEY_UP};
    match key {
        KEY_ESCAPE => close(s),
        KEY_LEFT | KEY_UP => turn(s, false),
        KEY_RIGHT | KEY_DOWN => turn(s, true),
        _ => match char::from_u32(ch) {
            Some('e' | 'E') => close(s),
            Some('a' | 'A') => turn(s, false),
            Some('d' | 'D' | ' ') => turn(s, true),
            _ => {}
        },
    }
}

/// The story in the language of the player.
pub fn words() -> impl Iterator<Item = &'static str> {
    STORY.into_iter().map(t)
}
