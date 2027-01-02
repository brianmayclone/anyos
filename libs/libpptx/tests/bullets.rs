// SPDX-License-Identifier: MIT
use libdocument::{
    Colour, Item, Level, ListShape,
    NumberKind::{Bullet, Decimal, LowerLetter, LowerRoman, UpperLetter, UpperRoman},
    Para, Paragraph, StyleId,
};
use libopc::{Limits, Package};
use libpptx::{read, write};
use libslides::{Block, Deck, Master, Shape, Slide, Text};
use std::rc::Rc;

#[test]
fn markers_survive_two_exports_on_paragraphs_and_master_levels() {
    let kinds = [Bullet, Decimal, LowerLetter, UpperLetter, LowerRoman, UpperRoman];
    let mut deck = Deck::default();
    let mut master = Master::default();
    let mut text = Text::default();
    for (i, kind) in kinds.into_iter().enumerate() {
        let marker = if kind == Bullet { "◆".into() } else { format!("%{}.", i + 1) };
        let mut list = ListShape::numbers();
        let mut level = Level::new(kind, &marker, i);
        level.letters.font = Some("Inter".into());
        level.letters.colour = Some(Colour::Rgb(0x224466 + i as u32));
        list.levels[i] = level;
        let item = Item { list: deck.lists.add(list), level: i as u8 };
        let mut p = Paragraph::styled("Item", StyleId(i as u32));
        p.own = Para { item: Some(Some(item)), left: Some(360000), first: Some(-90000), ..Para::default() };
        master.body[i].para = Para { left: Some(720000), ..p.own.clone() };
        text.blocks.push(Block::Paragraph(Rc::new(p)));
    }
    deck.masters.push(Rc::new(master));
    let shape = Shape { text: Some(text), ..Shape::default() };
    deck.add(0, Slide { shapes: vec![Rc::new(shape)], ..Slide::default() });

    assert!(libpptx::losses(&deck).is_empty());
    for _ in 0..2 {
        let bytes = write(&deck, None).unwrap();
        deck = read(&bytes).unwrap().0;
        let pkg = Package::open(bytes, &Limits::default()).unwrap();
        for part in ["ppt/slides/slide1.xml", "ppt/slideMasters/slideMaster1.xml"] {
            let xml = String::from_utf8(pkg.read(part).unwrap()).unwrap();
            assert!(xml.contains("<a:buChar"));
            assert_eq!(xml.matches("<a:buAutoNum").count(), 5);
        }
        let text = deck.slides[0].shapes[0].text.as_ref().unwrap();
        for (i, kind) in kinds.into_iter().enumerate() {
            let Block::Paragraph(p) = &text.blocks[i] else { panic!() };
            for (para, left) in [(&p.own, 360000), (&deck.masters[0].body[i].para, 720000)] {
                assert_eq!((para.left, para.first), (Some(left), Some(-90000)));
                let level = deck.lists.level(para.item.flatten().unwrap()).unwrap();
                assert_eq!(level.kind, kind);
                if kind == Bullet {
                    assert_eq!(level.text, "◆");
                }
                assert_eq!(level.letters.font.as_deref(), Some("Inter"));
                assert_eq!(level.letters.colour, Some(Colour::Rgb(0x224466 + i as u32)));
            }
        }
    }
}

#[test]
fn warn_for_number_formats_without_an_exact_equivalent() {
    let mut d = Deck::default();
    d.lists.add(ListShape::numbers());
    assert!(libpptx::losses(&d).is_empty());
    d.lists.shapes[0].levels[1].text = "%1.%2.".into();
    assert!(!libpptx::losses(&d).is_empty());
    d.lists.shapes[0] = ListShape::numbers();
    d.lists.shapes[0].levels[0].kind = libdocument::NumberKind::DecimalZero;
    assert!(!libpptx::losses(&d).is_empty());
}
