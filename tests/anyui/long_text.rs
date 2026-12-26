//! What the text control keeps between two pictures must be what a look at the
//! whole text gives.
use crate::control::*;
use crate::text_editor::TextEditor;

fn editor(text: &str) -> TextEditor {
    let mut e = TextEditor::new(ControlBase::new(1, 0, 0, 0, 260, 200));
    e.set_text(text.as_bytes());
    e.set_syntax(b"keywords=let\nline_comment=#\nblock_comment_start=/*\nblock_comment_end=*/\nstring_delimiters=\"\n");
    e
}

fn text(e: &TextEditor) -> String {
    String::from_utf8(e.get_text()).unwrap()
}

fn inside(text: &str) -> Vec<bool> {
    let mut open = false;
    text.split('\n').map(|line| {
        let begins = open;
        let mut rest = line;
        while let Some(at) = rest.find(if open { "*/" } else { "/*" }) {
            open = !open;
            rest = &rest[at + 2..];
        }
        begins
    }).collect()
}

fn check(e: &TextEditor) {
    let text = text(e);
    for (row, inside) in inside(&text).into_iter().enumerate() {
        assert_eq!(e.begins_in_comment(row), inside, "row {row} of {text:?}");
    }
    let hidden = |row: usize| e.folded_ranges.iter().any(|f| row > f.start && row <= f.end);
    let places: Vec<(usize, usize)> =
        (0..e.lines.len()).filter(|r| !hidden(*r)).flat_map(|r| (0..e.count_pieces(r)).map(move |p| (r, p))).collect();
    assert_eq!(e.visible_line_count(), places.len());
    for (index, place) in places.iter().enumerate() {
        assert_eq!(e.place_for_visible_index(index), *place);
        assert!(e.places_from(index).eq(places[index..].iter().copied()));
        if place.1 == 0 {
            assert_eq!(e.visible_index_for_row(place.0), index);
        }
    }
}

#[test]
fn editing_folding_and_undo_agree_with_the_whole_text() {
    let mut seed = 11u32;
    let mut next = move |n: usize| {
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        (seed >> 16) as usize % n.max(1)
    };
    for round in 0..120 {
        let mut e = editor("fn a() {\n    let b = 1;\n    if b {\n        c();\n    }\n}\n/* one\ntwo */\nfn d() {\n    let long = one two three four five six seven;\n}\nend");
        e.wraps = round % 3 == 0;
        let first = text(&e);
        let mut steps = vec![first.clone()];
        for _ in 0..25 {
            let row = next(e.line_count());
            e.set_cursor(row, next(12));
            let before = text(&e);
            match next(9) {
                0 => drop(e.handle_key_down(KEY_ENTER, 0, 0)),
                1 => drop(e.handle_key_down(KEY_BACKSPACE, 0, 0)),
                2 => drop(e.handle_key_down(KEY_DELETE, 0, 0)),
                3 => e.replace_range((row, 0), (row + next(3), 0), b"/* x\ny"),
                4 => e.replace_range((row, 0), (row, 0), b"*/"),
                5 => e.toggle_fold_at_cursor(),
                6 => drop(e.follow_text(before.replace("let", "var\nlet").as_bytes())),
                7 => drop(e.handle_key_down(KEY_DOWN, 0, MOD_ALT)),
                _ => drop(e.handle_key_down(0, 'x' as u32, 0)),
            }
            check(&e);
            if text(&e) != before {
                steps.push(text(&e));
            }
        }
        let last = steps.len() - 1;
        for (forward, expected) in [(false, steps[..last].iter().rev().collect::<Vec<_>>()), (true, steps[1..].iter().collect())] {
            for wanted in expected {
                // A step can leave the text as it is, as two that cancel out.
                let mut tries = 0;
                while text(&e) != *wanted {
                    assert!(e.step(forward) && tries < 30, "round {round}, forward {forward}");
                    tries += 1;
                }
                check(&e);
            }
        }
    }
}

#[test]
fn matches_follow_the_text() {
    let mut e = editor("one two\nthree\none");
    e.set_find(b"one", 0);
    assert_eq!(*e.found_rows(), [0, 2]);
    e.replace_range((1, 0), (1, 5), b"one");
    assert_eq!(*e.found_rows(), [0, 1, 2]);
    e.step(false);
    assert_eq!(*e.found_rows(), [0, 2]);
    e.set_find(b"three", 0);
    assert_eq!(*e.found_rows(), [1]);
}
