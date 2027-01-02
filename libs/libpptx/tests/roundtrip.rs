// SPDX-License-Identifier: MIT
use libopc::Builder;
use libpptx::{losses, read, write, Error};
use libslides::{whole::Sheet, *};
use std::rc::Rc;

// One black pixel, shared by both slides.
const PIXEL: &[u8] = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;";

fn body() -> Shape {
    Shape { role: Some(Role { kind: RoleKind::Body, index: 4 }), ..Shape::default() }
}

#[test]
fn edit_then_reorder_keeps_inheritance_notes_and_shared_picture() {
    let mut deck = Deck::default();
    let media = deck.add_media("gif", PIXEL.to_vec());
    let positions = [Place::new(1200, 100, 44000, 33000), Place::new(6400, 700, 54000, 33000)];
    let accents = [Slot::Accent1, Slot::Accent2];
    for i in 0..2 {
        let layout = Layout {
            name: format!("Layout {i}"),
            shapes: vec![Rc::new(Shape { place: Some(positions[i]), ..body() })],
            ..Layout::default()
        };
        let mut master = Master {
            name: format!("Master {i}"),
            shapes: vec![Rc::new(Shape { fill: Some(Fill::Even(Ink::theme(accents[i]))), ..body() })],
            layouts: vec![Rc::new(layout)],
            ..Master::default()
        };
        master.theme.name = format!("Theme {i}");
        deck.masters.push(Rc::new(master));
        let picture = Shape {
            place: Some(Place::new(10, 20, 200, 300)),
            kind: Kind::Picture { media, crop: [1000, 0, 250, 0], outline: Outline::named("rect") },
            ..Shape::default()
        };
        let slide = Slide {
            name: format!("Slide {i}"),
            layout: LayoutId { master: i, layout: 0 },
            hidden: i == 1,
            notes: Text::new(&format!("Note {i}\nA & B")).blocks,
            shapes: vec![Rc::new(Shape { text: Some(Text::new("Original")), ..body() }), Rc::new(picture)],
            ..Slide::default()
        };
        deck.add(i, slide);
    }
    let bytes = write(&deck, None).unwrap();
    let (mut edit, origin) = read(&bytes).unwrap();
    assert!(origin.unchanged(&edit));
    let second = Rc::make_mut(&mut edit.slides[1]);
    Rc::make_mut(&mut second.shapes[0]).text = Some(Text::new("Edited <Ω>"));
    assert!(!origin.unchanged(&edit));
    edit.slides.swap(0, 1);
    let saved = write(&edit, Some(&origin)).unwrap();
    assert_ne!(saved, bytes);
    let (result, _) = read(&saved).unwrap();
    assert_eq!(result.media.len(), 1);
    assert_eq!(result.media[0].data.as_slice(), PIXEL);
    assert_eq!(result.slides.len(), 2);
    assert_eq!(result.masters.len(), 2);
    for (s, i) in result.slides.iter().zip([1, 0]) {
        assert_eq!(s.name, format!("Slide {i}"));
        assert_eq!(s.hidden, i == 1);
        assert_eq!(text::plain(&s.notes), format!("Note {i}\nA & B"));
        assert_eq!(result.layout(s.layout).unwrap().name, format!("Layout {i}"));
        assert_eq!(result.theme(Sheet::Slide(s)).name, format!("Theme {i}"));
        let shape = &s.shapes[0];
        assert_eq!(shape.text.as_ref().unwrap().plain(), if i == 1 { "Edited <Ω>" } else { "Original" });
        assert!(shape.place.is_none() && shape.fill.is_none());
        let resolved = result.whole(Sheet::Slide(s), shape);
        assert_eq!(resolved.place, positions[i]);
        assert_eq!(resolved.fill, Fill::Even(Ink::theme(accents[i])));
        assert!(matches!(s.shapes[1].kind, Kind::Picture { media: 0, crop: [1000, 0, 250, 0], .. }));
    }
}

fn custom_package(include_slide: bool) -> Vec<u8> {
    let mut b = Builder::opc();
    let main = "ppt/presentation.xml";
    let slide = "ppt/slides/custom.xml";
    b.relate("", "officeDocument", main);
    let id = b.relate(main, "slide", slide);
    let ns = r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
    let rel = r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    let xml = format!(
        r#"<p:presentation {ns} {rel}><p:sldIdLst><p:sldId id="256" r:id="{id}"/></p:sldIdLst></p:presentation>"#
    );
    b.add(main, "application/xml", xml.into_bytes());
    if include_slide {
        let xml = format!(
            r#"<p:sld {ns}><p:cSld><p:spTree/></p:cSld><p:extLst><p:ext uri="urn:test"><extra xmlns="urn:test">keep</extra></p:ext></p:extLst></p:sld>"#
        );
        b.add(slide, "application/xml", xml.into_bytes());
        b.add("ppt/vbaProject.bin", "application/vnd.ms-office.vbaProject", vec![1, 2, 3]);
    }
    b.finish().unwrap()
}

#[test]
fn missing_slide_part_cannot_silently_disappear() {
    assert!(matches!(read(&custom_package(false)), Err(Error::Damaged | Error::Missing)));
}

#[test]
fn preserve_unknown_content_unchanged_and_warn_before_rebuilding() {
    let original = custom_package(true);
    let (mut deck, origin) = read(&original).unwrap();
    assert!(origin.has_macros());
    assert_eq!(write(&deck, Some(&origin)).unwrap(), original);
    Rc::make_mut(&mut deck.slides[0]).name = "Edited".into();
    let warnings = losses(&deck);
    assert!(warnings.contains(&Loss::Macros));
    assert!(warnings.iter().any(|loss| matches!(loss, Loss::Other(_))));
    let (fresh, clean) = read(&write(&deck, Some(&origin)).unwrap()).unwrap();
    assert!(!clean.has_macros());
    assert_eq!(fresh.slides[0].name, "Edited");
}

#[test]
fn remove_last_picture_and_keep_background() {
    let mut deck = Deck::default();
    let id = deck.add_media("gif", PIXEL.to_vec());
    deck.add_media("unknown", vec![42]);
    deck.add(
        0,
        Slide { ground: Some(Fill::Picture { media: id, crop: [10, 20, 0, 0], tile: true }), ..Slide::default() },
    );
    let (mut d, o) = read(&write(&deck, None).unwrap()).unwrap();
    assert_eq!(d.media.len(), 1);
    assert_eq!(d.slides[0].ground, deck.slides[0].ground);
    Rc::make_mut(&mut d.slides[0]).ground = None;
    let bytes = write(&d, Some(&o)).unwrap();
    let p = libopc::Package::open(bytes, &libopc::Limits::default()).unwrap();
    assert!(!p.names().any(|s| s.starts_with("ppt/media/")));
}

#[test]
fn export_refuses_more_shapes_than_import_can_read() {
    let mut deck = Deck::default();
    deck.add(0, Slide { shapes: vec![Rc::new(Shape::default()); 10001], ..Slide::default() });
    assert_eq!(write(&deck, None), Err(Error::TooLarge));
}

#[test]
fn unrepresentable_new_shape_warns_before_saving() {
    let mut deck = Deck::default();
    let free = Shape { kind: Kind::Form(Outline::Free(Rc::new(vec![]))), ..Shape::default() };
    deck.add(0, Slide { shapes: vec![Rc::new(free)], ..Slide::default() });
    assert!(losses(&deck).contains(&Loss::Shapes));
    assert!(matches!(write(&deck, None), Err(Error::Damaged)));
}
