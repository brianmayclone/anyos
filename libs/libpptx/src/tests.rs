// SPDX-License-Identifier: MIT
use super::package::*;
use alloc::vec::Vec;
use libopc::{Builder, Error, Limits, Package};

fn sample(list: &str, external: bool) -> Vec<u8> {
    let mut b = Builder::opc();
    let part = "nested/show.xml";
    b.relate("", "officeDocument", part);
    let mut w = root("p:presentation");
    let a = b.relate(part, "slide", "slides/red.xml");
    let z = if external {
        b.relate_external(part, "slide", "https://example.invalid/test")
    } else {
        b.relate(part, "slide", "slides/blue.xml")
    };
    w.start("p:sldIdLst");
    for id in list.chars() {
        let v = match id {
            'a' => &a,
            'z' => &z,
            _ => "missing",
        };
        w.empty("p:sldId", &[("r:id", v)]);
    }
    w.end();
    b.add(part, "application/xml", w.finish());
    for name in ["slides/red.xml", "slides/blue.xml"] {
        b.add(name, "application/xml", root("p:sld").finish());
    }
    b.finish().unwrap()
}

#[test]
fn order_comes_from_relationships() {
    let p = Package::open(sample("za", false), &Limits::default()).unwrap();
    assert_eq!(index(&p, &mut Default::default()).unwrap().slides, ["slides/blue.xml", "slides/red.xml"]);
}
#[test]
fn no_external_duplicate_or_missing_slide() {
    for (list, ext) in [("az", true), ("aa", false), ("?", false)] {
        let p = Package::open(sample(list, ext), &Limits::default()).unwrap();
        assert!(matches!(index(&p, &mut Default::default()), Err(Error::Damaged)));
    }
}
#[test]
fn notes_and_layout_relationships() {
    use alloc::rc::Rc;
    use libslides::*;
    let mut deck = Deck::default();
    let mut s = Slide::default();
    s.notes = Text::new("A & B\n<notes>").blocks;
    let mut title = Shape::text_box(Place::new(-40, 321, 25, 40), "A < B\n\nΩ");
    title.fill = Some(Fill::Even(Ink::theme(Slot::Accent1)));
    s.shapes.push(Rc::new(title));
    s.hidden = true;
    s.name = "Å & Ω".into();
    deck.add(0, s);
    let bytes = crate::write(&deck, None).unwrap();
    let p = Package::open(bytes.clone(), &Limits::default()).unwrap();
    let idx = index(&p, &mut Default::default()).unwrap();
    assert_eq!(idx.size, (12192000, 6858000));
    let part = &idx.slides[0];
    let rel = |part: &str, kind: &str| p.related(part, kind).unwrap().unwrap();
    let n = rel(part, "notesSlide");
    assert_eq!(&rel(&n, "slide"), part);
    assert_eq!(rel(&rel(part, "slideLayout"), "slideMaster"), idx.masters[0]);
    assert_eq!(rel(&idx.masters[0], "theme"), rel(&rel(&n, "notesMaster"), "theme"));
    let (d, o) = crate::read(&bytes).unwrap();
    let s = &d.slides[0];
    assert!(s.hidden);
    assert_eq!(s.name, "Å & Ω");
    assert_eq!(text::plain(&s.notes), "A & B\n<notes>");
    let sh = &s.shapes[0];
    assert_eq!(sh.place, Some(Place::new(-40, 321, 25, 40)));
    assert_eq!(sh.text.as_ref().unwrap().plain(), "A < B\n\nΩ");
    assert_eq!(sh.fill, Some(Fill::Even(Ink::theme(Slot::Accent1))));
    assert_eq!(crate::write(&d, Some(&o)).unwrap(), bytes);
}

extern crate std;
#[test]
#[ignore = "requires a synthetic presentation from a second application"]
fn interoperability() {
    use std::{env, fs};
    let bytes = fs::read(env::var("PPTX_INPUT").unwrap()).unwrap();
    let (d, _) = crate::read(&bytes).unwrap();
    let output = crate::write(&d, None).unwrap();
    fs::write(env::var("PPTX_OUTPUT").unwrap(), output).unwrap();
}
