//! Lines of the game and of players on the picture.
extern crate alloc;
#[path = "../../apps/forger/src/lines.rs"]
mod lines;
use lines::{forget, put};

#[test]
fn the_game_does_not_repeat_itself_but_players_may() {
    let mut l = Vec::new();
    put(&mut l, "W A S D: steer".into(), true, 0);
    put(&mut l, "Runa: hello".into(), false, 100);
    put(&mut l, "W A S D: steer".into(), true, 200);
    put(&mut l, "Runa: hello".into(), false, 300);
    let words: Vec<_> = l.iter().map(|(w, _)| w.as_str()).collect();
    assert_eq!(words, ["Runa: hello", "W A S D: steer", "Runa: hello"]);
    // It stays as long as if it had come now.
    forget(&mut l, 9150);
    assert_eq!(l.len(), 2);
    forget(&mut l, 9250);
    assert_eq!(l.len(), 1);
}

#[test]
fn only_the_last_lines_stay() {
    let mut l = Vec::new();
    (0..9).for_each(|i| put(&mut l, i.to_string(), true, i));
    assert_eq!((l.len(), l[0].0.as_str()), (6, "3"));
}
