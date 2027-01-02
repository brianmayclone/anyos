//! What was deleted before saving is there again after undoing and saving once more.
use libpptx::{read, write};
use libslides::{templates, Build, Desk, Effect, Kind, Outline, Part, Place, Shape, Slide, Start, Transition, Way};
use std::rc::Rc;

const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\nnot drawn here";

fn sample() -> Vec<u8> {
    let mut deck = templates::deck(0);
    let media = deck.add_media("png", PICTURE.to_vec());
    let slide = Rc::make_mut(&mut deck.slides[0]);
    slide.shapes.push(Rc::new(Shape {
        id: 90,
        place: Some(Place::new(0, 0, 30000, 30000)),
        kind: Kind::Picture { media, crop: [0; 4], outline: Outline::default() },
        ..Shape::default()
    }));
    slide.change = Transition { effect: Effect::Push(Way::Left), ..Transition::default() };
    slide.builds.push(Build {
        shape: 90, paragraph: None, part: Part::In, effect: Effect::Fly(Way::Left), start: Start::Click, delay: 0, time: 700,
    });
    deck.add(1, Slide::default());
    write(&deck, None).unwrap()
}

fn saved_after_undo(delete: impl FnOnce(&mut Desk)) {
    let first = sample();
    let (deck, origin) = read(&first).unwrap();
    let mut desk = Desk::new(deck.clone());
    delete(&mut desk);
    let second = write(desk.deck(), Some(&origin)).unwrap();
    let (less, origin) = read(&second).unwrap();
    assert!(less.media.is_empty() && less.slides.iter().all(|s| s.builds.is_empty()));
    assert!(desk.undo());
    let (again, _) = read(&write(desk.deck(), Some(&origin)).unwrap()).unwrap();
    assert!(again.slides == deck.slides && again.media == deck.media);
    assert_eq!(again.media[0].data[..], *PICTURE);
}

#[test]
fn a_picture_comes_back_with_its_animation() {
    saved_after_undo(|desk| {
        let id = desk.slide().unwrap().shapes.iter().find(|s| matches!(s.kind, Kind::Picture { .. })).unwrap().id;
        desk.choose(vec![id]);
        desk.delete_shapes();
    });
}

#[test]
fn a_slide_comes_back_with_its_transition() {
    saved_after_undo(|desk| assert!(desk.delete_slides(&[0])));
}
