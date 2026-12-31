//! What a user does with a document.
use libdocument::edit::*;
use libdocument::layout::{Address, Layout};
use libdocument::*;
use std::rc::Rc;

mod common;
use common::Even;

fn editor(paragraphs: &[&str]) -> Editor {
    let mut d = Document::new();
    d.body = paragraphs.iter().map(|p| Block::text(p)).collect();
    Editor::new(d)
}

fn place(block: usize, at: usize) -> Place {
    Place::new(Address::body(block), at)
}

fn select(e: &mut Editor, from: (usize, usize), to: (usize, usize)) {
    e.select(Selection { anchor: place(from.0, from.1), caret: place(to.0, to.1) });
}

/// Paragraphs with a bar between them, tables in brackets.
fn shown(blocks: &[Block]) -> String {
    let parts: Vec<String> = blocks.iter().map(|b| match b {
        Block::Paragraph(p) => p.text().to_string(),
        Block::Table(t) => format!("[{}]", t.rows.iter().map(|r| r.cells.iter().map(|c| shown(&c.blocks)).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join(";")),
        Block::Kept(_) => "?".into(),
    }).collect();
    parts.join("|")
}

fn body(e: &Editor) -> String {
    shown(&e.document().body)
}

#[test]
fn typing_is_undone_as_one() {
    let mut e = editor(&[""]);
    "Hallo".chars().for_each(|c| e.insert(&c.to_string()));
    e.enter();
    "du".chars().for_each(|c| e.insert(&c.to_string()));
    assert_eq!(body(&e), "Hallo|du");
    let version = e.version();
    e.undo();
    assert_eq!(body(&e), "Hallo|");
    e.undo();
    e.undo();
    assert_eq!((body(&e).as_str(), e.undo(), e.version()), ("", false, 1));
    (0..3).for_each(|_| assert!(e.redo()));
    assert_eq!((body(&e).as_str(), e.redo(), e.version()), ("Hallo|du", false, version));
}

#[test]
fn erasing() {
    let mut e = editor(&["Größe", "zwei", "drei"]);
    e.select(Selection::at(place(0, "Grö".len())));
    e.backspace();
    assert_eq!(body(&e), "Grße|zwei|drei");
    e.select(Selection::at(place(1, 0)));
    e.backspace();
    assert_eq!(body(&e), "Grßezwei|drei");
    select(&mut e, (0, 2), (1, 2));
    e.insert("X");
    assert_eq!(body(&e), "GrXei");
    e.erase_word(true);
    assert_eq!(body(&e), "ei");
    e.delete();
    e.delete();
    e.delete();
    assert_eq!(body(&e), "");
}

#[test]
fn headings_lead_to_text() {
    let mut e = editor(&["Titel"]);
    let heading = e.document().styles.by_name("heading 1").unwrap();
    e.set_style(heading);
    e.select(Selection::at(place(0, 5)));
    e.enter();
    e.insert("Text");
    assert_eq!(e.now().style, e.document().styles.usual);
    e.select(Selection::at(place(0, 2)));
    e.enter();
    assert_eq!((body(&e).as_str(), e.now().style), ("Ti|tel|Text", Some(heading)));
}

#[test]
fn formatting_shows_what_is_common() {
    let mut e = editor(&["eins zwei", "drei"]);
    let bold = Letters { bold: Some(true), ..Default::default() };
    select(&mut e, (0, 5), (1, 4));
    e.format(&bold);
    assert_eq!(e.now().letters.bold, Some(true));
    select(&mut e, (0, 0), (1, 4));
    assert_eq!((e.now().letters.bold, e.now().letters.italic), (None, Some(false)));
    e.select(Selection::at(place(0, 2)));
    e.format(&bold);
    e.insert("X");
    assert_eq!(e.now().letters.bold, Some(true));
    e.insert("Y");
    assert_eq!(e.now().letters.bold, Some(true));
    e.select_all();
    e.plain();
    assert_eq!(e.now().letters.bold, Some(false));
}

#[test]
fn lists() {
    let mut e = editor(&["a", "b", "c"]);
    select(&mut e, (0, 0), (1, 1));
    e.set_list(Some(NumberKind::Decimal));
    e.select(Selection::at(place(2, 1)));
    e.set_list(Some(NumberKind::Decimal));
    assert_eq!(e.document().lists.lists.len(), 1, "the list goes on");
    e.enter();
    e.indent(1);
    assert_eq!(e.now().list, Some(NumberKind::LowerLetter));
    e.enter();
    assert_eq!((body(&e).as_str(), e.now().list), ("a|b|c|", None), "an empty item ends the list");
}

#[test]
fn copy_and_paste() {
    let mut e = editor(&["eins", "zwei", "drei"]);
    select(&mut e, (0, 2), (2, 2));
    let part = e.copy();
    assert_eq!(shown(&part), "ns|zwei|dr");
    e.select(Selection::at(place(1, 2)));
    e.paste(part);
    assert_eq!(body(&e), "eins|zwns|zwei|drei|drei");
    e.insert("X");
    assert_eq!(body(&e), "eins|zwns|zwei|drXei|drei");
}

#[test]
fn tables() {
    let mut e = editor(&["a", ""]);
    e.select(Selection::at(place(1, 0)));
    e.insert_table(2, 2, 1000);
    for text in ["1", "2", "3", "4"] {
        e.insert(text);
        e.next_cell(false);
    }
    assert_eq!(body(&e), "a|[1,2;3,4;,]|");
    e.add_column(false);
    e.insert("n");
    assert_eq!(body(&e), "a|[,1,2;,3,4;n,,]|");
    e.remove_column();
    e.remove_row();
    assert_eq!(body(&e), "a|[1,2;3,4]|");
    // From the text into a cell: cells stay, their text goes.
    e.select(Selection { anchor: place(0, 0), caret: Place::new(Address::body(1).inside(0, 1, 0), 1) });
    e.delete();
    assert_eq!(body(&e), "|[,;3,4]|");
    e.undo();
    e.select(Selection::at(Place::new(Address::body(1).inside(0, 0, 0), 0)));
    e.backspace();
    assert_eq!(body(&e), "a|[1,2;3,4]|", "nothing leaves a cell");
    e.remove_table();
    assert_eq!(body(&e), "a|");
}

#[test]
fn search_and_replace() {
    let mut e = editor(&["Straße und straße", "STRASSE Straßen"]);
    let mut search = Search { text: "straße".into(), ..Default::default() };
    assert_eq!(e.find(&search).len(), 3);
    search.words = true;
    assert_eq!(e.find(&search).len(), 2);
    assert_eq!(e.replace_all(&search, "Weg"), 2);
    assert_eq!(body(&e), "Weg und Weg|STRASSE Straßen");
    e.undo();
    search.case = true;
    assert!(e.find_next(&search, false) && e.find_next(&search, true));
    assert_eq!(e.text(), "straße");
    e.replace(&search, "");
    assert_eq!(body(&e), "Straße und |STRASSE Straßen");
}

#[test]
fn moving_by_lines() {
    let mut e = editor(&[&"wort ".repeat(60), "kurz", "ende hier"]);
    let layout = Layout::new(e.document(), &mut Even);
    e.select(Selection::at(place(0, 12)));
    e.go(Step::Down, false, &layout, 0);
    let second = e.selection().caret.at;
    assert!(second > 12);
    e.go(Step::Up, false, &layout, 0);
    assert_eq!(e.selection().caret.at, 12);
    e.go(Step::LineEnd, true, &layout, 0);
    assert_eq!(e.selection().caret.at, second - 13);
    e.go(Step::End, false, &layout, 0);
    e.go(Step::Up, false, &layout, 0);
    assert_eq!(e.selection().caret, place(1, 4));
    e.go(Step::Down, false, &layout, 0);
    assert_eq!(e.selection().caret, place(2, 9), "keeps its column");
    e.go(Step::WordLeft, false, &layout, 0);
    assert_eq!(e.selection().caret, place(2, 5));
}

/// Any order of commands leaves a sound document, and undoing leads back to the start.
#[test]
fn random_work() {
    let mut seed = 11u64;
    let mut dice = |below: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize % below.max(1)
    };
    for _ in 0..60 {
        let mut e = editor(&["eins zwei drei", "", "Größe 👨‍👩‍👧 é"]);
        let start = e.document().body.clone();
        let mut layout = Layout::default();
        for _ in 0..60 {
            let mut all = Vec::new();
            layout::each_paragraph(&e.document().body, 0, &[], &mut |a, p| all.push((a, p.text().len())));
            let any = |dice: &mut dyn FnMut(usize) -> usize| {
                let (a, len) = all[dice(all.len())].clone();
                Place::new(a, dice(len + 1))
            };
            if dice(2) == 0 {
                let anchor = any(&mut dice);
                let caret = if dice(2) == 0 { any(&mut dice) } else { anchor.clone() };
                e.select(Selection { anchor, caret });
            }
            match dice(20) {
                0 => e.enter(),
                1 => e.backspace(),
                2 => e.delete(),
                3 => { e.insert_table(1 + dice(3), 1 + dice(3), 5_000_000); }
                4 => e.add_row(dice(2) == 0),
                5 => e.add_column(dice(2) == 0),
                6 => e.remove_row(),
                7 => e.remove_column(),
                8 => e.remove_table(),
                9 => {
                    let part = e.copy();
                    e.select(Selection::at(any(&mut dice)));
                    e.paste(part);
                }
                10 => e.set_list([None, Some(NumberKind::Bullet), Some(NumberKind::Decimal)][dice(3)]),
                11 => e.indent(1),
                12 => e.erase_word(dice(2) == 0),
                13 => e.insert_object(Object::PageBreak),
                14 => {
                    e.next_cell(dice(2) == 0);
                }
                15 => {
                    if let Some(at) = e.in_table() {
                        e.change_table(&at.table, |t| {
                            if t.rows.len() > 1 && !t.rows[0].cells.is_empty() && !t.rows[1].cells.is_empty() {
                                (t.rows[0].cells[0].merge, t.rows[1].cells[0].merge) = (Merge::Below, Merge::Above);
                            }
                        });
                    }
                }
                16 => e.go([Step::Up, Step::Down, Step::PageDown, Step::LineEnd][dice(4)], dice(2) == 0, &layout, 0),
                17 => e.format(&Letters { bold: Some(true), ..Default::default() }),
                _ => e.insert(["x", "ab cd\nef", "ä", " "][dice(4)]),
            }
            if e.take_stale() {
                layout.reset();
            }
            layout.update(e.document(), &mut Even);
            assert!(e.paragraph(&e.selection().caret.address).is_some());
            assert!(e.paragraph(&e.selection().anchor.address).is_some());
            layout::each_paragraph(&e.document().body, 0, &[], &mut |_, p| assert!(p.is_sound(), "{p:?}"));
            let fresh = Layout::new(e.document(), &mut Even);
            assert_eq!(fresh.pages.len(), layout.pages.len(), "kept lines are the same as new ones");
        }
        while e.undo() {}
        assert_eq!(shown(&e.document().body), shown(&start));
        assert!(e.document().body.iter().zip(&start).all(|(a, b)| matches!((a, b), (Block::Paragraph(a), Block::Paragraph(b)) if Rc::ptr_eq(a, b))));
    }
}

#[test]
fn copied_notes_are_notes_of_their_own() {
    let mut e = editor(&["abc"]);
    e.place(place(0, 3), false);
    e.insert_note(NoteKind::Foot);
    e.insert("Note");
    e.select_all();
    select(&mut e, (0, 0), (0, 6));
    let copy = e.copy();
    e.place(place(0, 6), false);
    assert!(e.paste(copy));
    let stories = |e: &Editor| -> Vec<usize> {
        e.paragraph(&Address::body(0)).unwrap().objects().iter().filter_map(|o| if let Object::Note { story, .. } = o { Some(*story) } else { None }).collect()
    };
    assert_eq!(stories(&e), [0, 1]);
    assert_eq!(e.document().stories[0], e.document().stories[1]);
    e.undo();
    assert_eq!((stories(&e), e.document().stories.len()), (vec![0], 1));
    // What was cut keeps its note.
    select(&mut e, (0, 0), (0, 6));
    let copy = e.copy();
    e.delete();
    e.paste(copy);
    assert_eq!((stories(&e), e.document().stories.len()), (vec![0], 1));
}

#[test]
fn tables_do_not_get_too_deep() {
    let mut e = editor(&["a"]);
    for n in 0..12 {
        assert_eq!(e.insert_table(1, 1, 5_000_000), n < DEEPEST_TABLE);
    }
    let table = vec![Block::Table(Rc::new(Table::new(1, 1, 5_000_000)))];
    assert!(!e.paste(table.clone()));
    e.place(place(0, 0), false);
    let before = e.document().clone();
    assert!(!e.paste_from(|_| Vec::new()));
    assert_eq!(e.document().body, before.body);
}
