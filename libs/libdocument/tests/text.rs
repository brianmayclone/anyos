//! Changes of a paragraph keep text, spans and objects together.
use libdocument::*;
use std::rc::Rc;

fn bold() -> Span {
    Span { own: Rc::new(Letters { bold: Some(true), ..Default::default() }), ..Default::default() }
}

fn sample() -> Paragraph {
    let mut p = Paragraph::new("Grüße ");
    p.push("fett", bold());
    p.push_object(Object::PageBreak, Span::default());
    p.push(" Ende", Span::default());
    p
}

fn shown(p: &Paragraph) -> String {
    assert!(p.is_sound(), "{p:?}");
    p.runs().map(|(r, s)| format!("{}{}|", &p.text()[r], if s.own.bold == Some(true) { "*" } else { "" })).collect()
}

#[test]
fn cut_and_join() {
    let mut p = sample();
    assert_eq!(shown(&p), "Grüße |fett*|\u{FFFC} Ende|");
    let rest = p.split("Grüße fe".len());
    assert_eq!((shown(&p).as_str(), shown(&rest).as_str()), ("Grüße |fe*|", "tt*|\u{FFFC} Ende|"));
    p.join(rest);
    assert_eq!(shown(&p), "Grüße |fett*|\u{FFFC} Ende|");
    assert_eq!(p.object_at("Grüße fett".len()), Some(&Object::PageBreak));
}

#[test]
fn typing_takes_the_format_before() {
    let mut p = sample();
    p.insert("Grüße fett".len(), "er");
    assert_eq!(shown(&p), "Grüße |fetter*|\u{FFFC} Ende|");
    p.format(0..5, |s| s.own = bold().own);
    p.remove(0.."Grüße ".len());
    assert_eq!(shown(&p), "fetter*|\u{FFFC} Ende|");
    p.remove(0..p.text().len());
    assert!(p.is_sound() && p.is_empty() && p.objects().is_empty());
    p.insert(0, "neu");
    assert_eq!(shown(&p), "neu|");
}

#[test]
fn random_changes_stay_sound() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut dice = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below.max(1) as u64) as usize
    };
    let mut p = sample();
    for _ in 0..50_000 {
        let (a, b) = (dice(p.text().len() + 3), dice(p.text().len() + 3));
        let range = a.min(b)..a.max(b);
        match dice(6) {
            0 => p.remove(range),
            1 => p.format(range, |s| s.own = bold().own),
            2 => p.format(range, |s| s.link = Some("x".into())),
            3 => p.replace(range, &sample()),
            4 => {
                let rest = p.split(a);
                assert!(rest.is_sound());
                p.join(rest);
            }
            _ => p.insert(a, "äß\u{FFFC}x"),
        }
        assert!(p.is_sound(), "{p:?}");
        if p.text().len() > 400 {
            p.remove(100..400);
        }
    }
}

#[test]
fn lists_count() {
    let mut lists = Lists::default();
    let list = lists.add(ListShape::numbers());
    lists.shapes[0].levels[1].text = "%1.%2".into();
    let mut numbers = Numbers::default();
    let mut next = |level| numbers.next(&lists, Item { list, level }).unwrap();
    assert_eq!([next(0), next(0), next(1), next(1), next(0), next(1)], ["1.", "2.", "2.a", "2.b", "3.", "3.a"]);
    assert_eq!(list::number(NumberKind::UpperRoman, 1994), "MCMXCIV");
    assert_eq!(list::number(NumberKind::LowerLetter, 28), "bb");
}

#[test]
fn styles_inherit() {
    let document = Document::new();
    let heading = document.styles.by_key("Heading1", StyleKind::Paragraph);
    let (look, shape) = (document.styles.look(heading), document.styles.shape(heading));
    assert_eq!((&*look.font, look.size, look.bold), ("Inter", 36, true));
    assert_eq!((shape.outline, shape.keep_next), (0, true));
    assert!(document.styles.circular(heading.unwrap(), heading.unwrap()));
}
