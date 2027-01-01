// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! What a user does: slides, shapes, texts, dragging, undo.

use libdocument::layout::{Face, Measure, EM};
use libslides::desk::*;
use libslides::length::INCH;
use libslides::*;

/// Every letter is half as wide as it is high.
struct Plain;
impl Measure for Plain {
    fn face(&mut self, _: &str, bold: bool, _: bool) -> Face {
        bold as Face
    }
    fn height(&mut self, _: Face) -> (i32, i32) {
        (EM * 8 / 10, EM * 2 / 10)
    }
    fn advance(&mut self, _: Face, _: char) -> i32 {
        EM / 2
    }
}

fn empty() -> Desk {
    let mut desk = Desk::new(templates::deck(0));
    desk.add_slide(Some(LayoutId { master: 0, layout: 6 }));
    desk
}

fn with_boxes(places: &[(i64, i64)]) -> Desk {
    let mut desk = empty();
    for (x, y) in places {
        let place = Place::new(x * INCH, y * INCH, INCH, INCH);
        desk.insert(vec![Shape { place: Some(place), fill: Some(Fill::Even(Ink::rgb(0xFF0000))), ..Default::default() }]);
    }
    desk.choose(vec![]);
    desk
}

fn mouse(kind: PointerKind, x: f64, y: f64) -> Pointer {
    let at = ((x * INCH as f64) as i64, (y * INCH as f64) as i64);
    Pointer { kind, at, pressed: kind != PointerKind::Up, second: false, shift: false, ctrl: false, alt: false, reach: INCH / 20 }
}

fn drag(desk: &mut Desk, from: (f64, f64), to: (f64, f64)) {
    desk.pointer(mouse(PointerKind::Down, from.0, from.1));
    desk.pointer(mouse(PointerKind::Move, (from.0 + to.0) / 2., (from.1 + to.1) / 2.));
    desk.pointer(mouse(PointerKind::Move, to.0, to.1));
    desk.pointer(mouse(PointerKind::Up, to.0, to.1));
}

fn area(desk: &Desk, number: usize) -> (i64, i64, i64, i64) {
    let a = desk.slide().unwrap().shapes[number].place.unwrap().area;
    (a.x * 100 / INCH, a.y * 100 / INCH, a.w * 100 / INCH, a.h * 100 / INCH)
}

#[test]
fn slides_move_copy_and_go() {
    let mut desk = Desk::new(templates::deck(0));
    for _ in 0..3 {
        desk.add_slide(None);
    }
    assert_eq!(desk.deck().layout(desk.slide().unwrap().layout).unwrap().kind, LayoutKind::TitleBody);
    let ids = |desk: &Desk| desk.deck().slides.iter().map(|s| s.id).collect::<Vec<_>>();
    let [a, b, c, d] = ids(&desk)[..] else { panic!() };
    assert!(desk.move_slides(&[0, 2], 4));
    assert_eq!(ids(&desk), [b, d, a, c]);
    assert!(!desk.move_slides(&[2, 3], 4));
    assert!(desk.move_slides(&[3], 0));
    assert_eq!(ids(&desk), [c, b, d, a]);
    assert!(desk.undo() && desk.undo());
    assert_eq!(ids(&desk), [a, b, c, d]);
    desk.duplicate_slides(&[1]);
    assert_eq!((ids(&desk).len(), desk.place()), (5, 2));
    assert!(ids(&desk).iter().filter(|i| **i == b).count() == 1);
    assert!(!desk.delete_slides(&[0, 1, 2, 3, 4]));
    assert!(desk.delete_slides(&[2, 3]));
    assert_eq!(ids(&desk), [a, b, d]);
    assert_eq!(desk.place(), 2);
}

#[test]
fn writing_goes_into_the_shape_and_back() {
    let mut desk = Desk::new(templates::deck(0));
    let title = desk.slide().unwrap().shapes[0].id;
    assert!(desk.write_in(title));
    desk.lay(&mut Plain);
    for letter in ["A", "b", "c"] {
        desk.write(Stroke::Letter, |e| e.insert(letter));
        desk.lay(&mut Plain);
    }
    let text = |desk: &Desk| desk.slide().unwrap().shapes[0].text.as_ref().unwrap().plain();
    assert_eq!(text(&desk), "Abc");
    // One run of letters is one step.
    assert!(desk.undo());
    assert_eq!(text(&desk), "");
    assert!(!desk.can_undo());
    assert!(desk.redo());
    assert_eq!(text(&desk), "Abc");
    assert_eq!(desk.writing().unwrap().shape, title);
}

#[test]
fn an_empty_text_box_goes_away() {
    let mut desk = empty();
    desk.insert(vec![Shape::text_box(Place::new(0, 0, INCH, INCH), "")]);
    let id = desk.chosen()[0];
    desk.write_in(id);
    desk.write(Stroke::Letter, |e| e.insert("x"));
    desk.choose(vec![]);
    assert_eq!(desk.slide().unwrap().shapes.len(), 1);
    desk.write_in(id);
    desk.write(Stroke::Erase, |e| e.backspace());
    desk.choose(vec![]);
    assert!(desk.slide().unwrap().shapes.is_empty());
}

#[test]
fn levels_follow_the_tabulator() {
    let mut desk = Desk::new(templates::deck(0));
    desk.add_slide(None);
    let body = desk.slide().unwrap().shapes[1].id;
    desk.write_in(body);
    desk.write(Stroke::Letter, |e| e.insert("one"));
    desk.write(Stroke::Other, |e| e.enter());
    desk.indent(1);
    desk.write(Stroke::Letter, |e| e.insert("two"));
    let slide = desk.slide().unwrap();
    let levels: Vec<usize> = slide.shapes[1].text.as_ref().unwrap().blocks.iter().map(|b| {
        let Block::Paragraph(p) = b else { panic!() };
        text::level(p)
    }).collect();
    assert_eq!(levels, [0, 1]);
}

#[test]
fn dragging_moves_and_snaps() {
    let mut desk = with_boxes(&[(1, 1), (5, 3)]);
    // Nearly at the upper edge of the other one.
    drag(&mut desk, (1.5, 1.5), (3.0, 3.53));
    assert_eq!(area(&desk, 0), (250, 300, 100, 100));
    assert!(desk.guides().is_empty());
    assert!(desk.undo());
    assert_eq!(area(&desk, 0), (100, 100, 100, 100));
}

#[test]
fn corners_size_and_the_handle_above_turns() {
    let mut desk = with_boxes(&[(2, 2)]);
    desk.choose(vec![1]);
    drag(&mut desk, (3.0, 3.0), (4.5, 3.4));
    assert_eq!(area(&desk, 0), (200, 200, 250, 140));
    // The handle is five reaches above the middle of the upper edge.
    let top = 2.0 - AWAY as f64 / 20.;
    drag(&mut desk, (3.25, top), (8.0, 2.7));
    let place = desk.slide().unwrap().shapes[0].place.unwrap();
    assert_eq!(place.turn, TURN / 4);
    // The corner that stays keeps its place when a turned shape is sized.
    let before = around(&place);
    drag(&mut desk, (before.x as f64 / INCH as f64, before.bottom() as f64 / INCH as f64), (2.0, 4.8));
    let after = around(&desk.slide().unwrap().shapes[0].place.unwrap());
    assert!((before.right() - after.right()).abs() < 1000 && (before.y - after.y).abs() < 1000);
    assert!(after.w > before.w);
}

#[test]
fn ends_of_lines_can_cross() {
    let mut desk = empty();
    desk.insert(vec![Shape { place: Some(Place::new(INCH, INCH, INCH, INCH)), kind: Kind::Line(Outline::named("line")), ..Default::default() }]);
    drag(&mut desk, (2.0, 2.0), (0.3, 3.1));
    let place = desk.slide().unwrap().shapes[0].place.unwrap();
    assert!(place.flip_h && !place.flip_v);
    assert_eq!(area(&desk, 0).2, 70);
}

#[test]
fn a_frame_chooses_and_shift_adds() {
    let mut desk = with_boxes(&[(1, 1), (3, 1), (6, 5)]);
    drag(&mut desk, (0.5, 0.5), (3.5, 1.5));
    assert_eq!(desk.chosen(), [1, 2]);
    desk.pointer(Pointer { shift: true, ..mouse(PointerKind::Down, 6.5, 5.5) });
    desk.pointer(mouse(PointerKind::Up, 6.5, 5.5));
    assert_eq!(desk.chosen(), [1, 2, 3]);
    desk.align(Edge::Top);
    assert_eq!([0, 1, 2].map(|n| area(&desk, n).1), [100; 3]);
    desk.distribute(false);
    assert_eq!([0, 1, 2].map(|n| area(&desk, n).0), [100, 350, 600]);
}

#[test]
fn groups_come_apart_as_they_were() {
    let mut desk = with_boxes(&[(1, 1), (3, 2)]);
    desk.choose_all();
    desk.group();
    assert_eq!(desk.slide().unwrap().shapes.len(), 1);
    assert_eq!(area(&desk, 0), (100, 100, 300, 200));
    desk.change_places(|p| p.turn = TURN / 2);
    desk.ungroup();
    assert_eq!([0, 1].map(|n| area(&desk, n)), [(300, 200, 100, 100), (100, 100, 100, 100)]);
    assert_eq!(desk.chosen().len(), 2);
}

#[test]
fn order_changes_by_one_or_all() {
    let mut desk = with_boxes(&[(1, 1), (2, 1), (3, 1)]);
    let ids = |desk: &Desk| desk.slide().unwrap().shapes.iter().map(|s| s.id).collect::<Vec<_>>();
    desk.choose(vec![1]);
    desk.arrange(Move::Forward);
    assert_eq!(ids(&desk), [2, 1, 3]);
    desk.arrange(Move::Front);
    assert_eq!(ids(&desk), [2, 3, 1]);
    let version = desk.version();
    desk.arrange(Move::Forward);
    assert_eq!(desk.version(), version);
    desk.arrange(Move::Back);
    assert_eq!(ids(&desk), [1, 2, 3]);
}

#[test]
fn copies_take_their_pictures_along() {
    let mut desk = empty();
    let media = desk.add_media("png", vec![1, 2, 3]);
    desk.insert(vec![Shape { place: Some(Place::new(0, 0, INCH, INCH)), kind: Kind::Picture { media, crop: [0; 4], outline: Outline::default() }, ..Default::default() }]);
    let clip = desk.copy();
    let mut other = empty();
    other.add_media("png", vec![9]);
    other.paste(&clip, INCH);
    let shape = &other.slide().unwrap().shapes[0];
    let Kind::Picture { media, .. } = shape.kind else { panic!() };
    assert_eq!(*other.deck().media[media].data, [1, 2, 3]);
    assert_eq!(shape.place.unwrap().area.x, INCH);
}

#[test]
fn another_layout_or_template_keeps_what_was_written() {
    let mut desk = Desk::new(templates::deck(0));
    desk.add_slide(None);
    for (number, text) in ["Title", "Body"].into_iter().enumerate() {
        let id = desk.slide().unwrap().shapes[number].id;
        desk.write_in(id);
        desk.write(Stroke::Letter, |e| e.insert(text));
    }
    let written = |desk: &Desk| desk.slide().unwrap().shapes.iter().filter_map(|s| Some(s.text.as_ref()?.plain())).filter(|t| !t.is_empty()).collect::<Vec<_>>();
    desk.set_layout(&[1], LayoutId { master: 0, layout: 3 });
    assert_eq!(desk.slide().unwrap().shapes.len(), 3);
    desk.set_layout(&[1], LayoutId { master: 0, layout: 6 });
    assert_eq!(written(&desk), ["Title", "Body"]);
    desk.set_layout(&[1], LayoutId { master: 0, layout: 1 });
    assert_eq!(desk.slide().unwrap().shapes.len(), 2);
    for template in 0..templates::NAMES.len() {
        desk.set_template(template);
        assert_eq!(written(&desk), ["Title", "Body"]);
        assert_eq!(desk.deck().slides.len(), 2);
        assert_eq!(desk.deck().masters[0].name, templates::NAMES[template]);
    }
}

#[test]
fn a_long_text_becomes_smaller() {
    let desk = Desk::new(templates::deck(0));
    let deck = desk.deck();
    let layout = deck.layout(LayoutId { master: 0, layout: 1 }).unwrap();
    let slide = templates::slide(deck, LayoutId { master: 0, layout: 1 });
    let whole = deck.whole(whole::Sheet::Slide(&slide), &slide.shapes[1]);
    assert_eq!(layout.kind, LayoutKind::TitleBody);
    let lines = |count: usize| (0..count).map(|_| Block::text("A line of the list")).collect::<Vec<_>>();
    assert_eq!(lay::lay(&whole, &lines(3), &deck.lists, &mut Plain).size, 1000);
    let laid = lay::lay(&whole, &lines(20), &deck.lists, &mut Plain);
    assert!(laid.size < 1000 && laid.height <= whole.room().1);
}

#[test]
fn looks_change_for_a_whole_shape_and_a_selection() {
    let mut desk = Desk::new(templates::deck(0));
    let id = desk.slide().unwrap().shapes[0].id;
    desk.write_in(id);
    desk.write(Stroke::Letter, |e| e.insert("one two"));
    desk.lay(&mut Plain);
    assert!(desk.writing().unwrap().caret().is_some() && desk.writing().unwrap().marks().is_empty());
    desk.select(|e| e.select_all());
    assert_eq!(desk.writing().unwrap().marks().len(), 1);
    desk.choose(vec![id]);
    let bold = |desk: &Desk| desk.now().unwrap().letters.italic;
    assert_ne!(bold(&desk), Some(true));
    desk.change_text(|e| e.format(&libdocument::Letters { italic: Some(true), ..Default::default() }));
    assert_eq!(bold(&desk), Some(true));
    desk.undo();
    assert_ne!(bold(&desk), Some(true));
}

#[test]
fn notes_are_one_step() {
    let mut desk = Desk::new(templates::deck(0));
    ["a", "ab", "ab\nc"].into_iter().for_each(|t| desk.set_notes(t));
    assert_eq!(text::plain(&desk.slide().unwrap().notes), "ab\nc");
    desk.undo();
    assert!(desk.slide().unwrap().notes.is_empty() && !desk.can_undo());
}

#[test]
fn notes_of_another_slide_are_another_step() {
    let mut desk = Desk::new(templates::deck(0));
    desk.duplicate_slides(&[0]);
    let notes = |desk: &Desk| desk.deck().slides.iter().map(|s| text::plain(&s.notes)).collect::<Vec<_>>();
    desk.go_to(0);
    desk.set_notes("first");
    desk.go_to(1);
    desk.set_notes("second");
    desk.undo();
    assert_eq!(notes(&desk), ["first", ""]);
    desk.redo();
    desk.end_notes();
    desk.set_notes("second, after saving");
    desk.undo();
    assert_eq!(notes(&desk), ["first", "second"]);
}

#[test]
fn another_presentation_never_has_a_known_version() {
    let old = Desk::new(templates::deck(0));
    let mut new = Desk::new(templates::deck(1));
    assert_ne!(old.version(), new.version());
    let before = new.version();
    new.set_notes("a");
    assert!(new.version() != before && new.version() != old.version());
}
