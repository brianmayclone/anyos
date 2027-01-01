// SPDX-License-Identifier: MIT
use libopc::{Limits, Package};
use libpptx::{read, write};
use libslides::{Deck, Ink, Kind, Outline, Place, Shadow, Shape, Slide, Slot};
use std::{collections::BTreeSet, rc::Rc};

const PIXEL: &[u8] = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;";
const GROUP: &str = "https://example.org/view?a=1&b=2";
const IMAGE: &str = "https://example.org/image?size=1&colour=black";

#[test]
fn nested_groups_keep_child_coordinates_links_effects_and_picture() {
    let mut deck = Deck::default();
    let media = deck.add_media("gif", PIXEL.to_vec());
    let picture = Rc::new(Shape {
        kind: Kind::Picture { media, crop: [320, 0, 100, 0], outline: Outline::named("ellipse") },
        place: Some(Place::new(400, 900, 2000, 3000)),
        link: Some(IMAGE.into()),
        shadow: Some(None),
        ..Shape::default()
    });
    let local = Place::new(-200, 300, 10000, 8000).area;
    let group = Rc::new(Shape {
        // Even without the outer off/ext this group needs its own chOff/chExt.
        kind: Kind::Group { inner: local, shapes: vec![picture.clone()] },
        ..Shape::default()
    });
    let coordinates = Place::new(700, -800, 83000, 75000).area;
    let place = Place { turn: 900000, flip_h: true, ..Place::new(20000, 30000, 42000, 36000) };
    let shade = Shadow { ink: Ink::theme(Slot::Accent2).clear(120), blur: 800, away: 9000, turn: 2700000 };
    let outer = Rc::new(Shape {
        kind: Kind::Group { inner: coordinates, shapes: vec![group] },
        place: Some(place),
        shadow: Some(Some(shade)),
        link: Some(GROUP.into()),
        ..Shape::default()
    });
    deck.add(0, Slide { shapes: vec![outer, Rc::new(Shape::default())], ..Slide::default() });

    for _ in 0..2 {
        let bytes = write(&deck, None).unwrap();
        deck = read(&bytes).unwrap().0;
        let pkg = Package::open(bytes, &Limits::default()).unwrap();
        let rels = pkg.relationships("ppt/slides/slide1.xml").unwrap();
        for url in [GROUP, IMAGE] {
            assert!(rels.iter().any(|r| r.external && r.kind == "hyperlink" && r.target == url));
        }
        let shapes = &deck.slides[0].shapes;
        let mut ids = BTreeSet::from([1]); // Root shape tree.
        for shape in shapes {
            shape.each(&mut |s| assert!(s.id > 0 && ids.insert(s.id)));
        }
        assert_eq!(ids.len(), 5);
        assert_eq!(shapes.len(), 2);
        let outer = &shapes[0];
        assert_eq!(outer.place, Some(place));
        assert_eq!(outer.link.as_deref(), Some(GROUP));
        assert_eq!(outer.shadow, Some(Some(shade)));
        let Kind::Group { inner, shapes: children } = &outer.kind else { panic!() };
        assert_eq!(*inner, coordinates);
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].shadow, None);
        let Kind::Group { inner, shapes: members } = &children[0].kind else { panic!() };
        assert_eq!(*inner, local);
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].link.as_deref(), Some(IMAGE));
        assert_eq!(members[0].shadow, Some(None));
        assert_eq!(members[0].place, picture.place);
        assert_eq!(members[0].kind, picture.kind);
        assert_eq!(deck.media.len(), 1);
        assert_eq!(deck.media[0].data.as_slice(), PIXEL);
    }
}

#[test]
fn nested_groups_share_the_depth_limit_and_report_unsupported_children() {
    let mut node = Rc::new(Shape { kind: Kind::Other { picture: None }, ..Shape::default() });
    for _ in 0..=libslides::DEEPEST {
        node = Rc::new(Shape {
            kind: Kind::Group { inner: Place::new(0, 0, 500, 500).area, shapes: vec![node] },
            ..Shape::default()
        });
    }
    let mut d = Deck::default();
    d.add(0, Slide { shapes: vec![node], ..Slide::default() });
    assert!(libpptx::losses(&d).contains(&libslides::Loss::Shapes));
    assert!(matches!(write(&d, None), Err(libpptx::Error::TooLarge)));
}
