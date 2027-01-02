// SPDX-License-Identifier: MIT
//! Motion must survive a fresh export, not just reuse of the original archive.
use libopc::{Builder, Limits, Package};
use libpptx::{losses, read, write};
use libslides::{templates, Build, Deck, Effect, Kind, Part, Place, Shape, Slide, Start, Transition, Way};
use std::rc::Rc;

fn reload(deck: &Deck) -> Deck {
    assert!(losses(deck).is_empty(), "{:?}", losses(deck));
    let bytes = write(deck, None).unwrap();
    let (fresh, _) = read(&bytes).unwrap();
    assert!(losses(&fresh).is_empty(), "{:?}", losses(&fresh));
    assert!(write(&fresh, None).unwrap() == bytes);
    fresh
}

#[test]
fn transitions_keep_direction_duration_and_advance_independently() {
    let mut deck = templates::deck(0);
    let mut effects = vec![Effect::None, Effect::Fade { black: false }, Effect::Fade { black: true }, Effect::Zoom];
    for way in [Way::Left, Way::Right, Way::Up, Way::Down] {
        effects.extend([Effect::Push(way), Effect::Wipe(way), Effect::Cover(way), Effect::Uncover(way)]);
    }
    for (n, effect) in effects.into_iter().enumerate() {
        let after = [Some(0), None, Some(4307)][n % 3];
        let change = Transition { effect, time: 518 + n as u32, after, on_click: n % 3 != 0 };
        deck.add(n + 1, Slide { change, ..Slide::default() });
    }
    let fresh = reload(&deck);
    assert_eq!(fresh.slides.len(), deck.slides.len());
    for (expected, actual) in deck.slides.iter().zip(&fresh.slides) {
        assert_eq!(expected.change, actual.change);
    }
}

#[test]
fn builds_follow_their_renumbered_targets_across_a_group() {
    let mut deck = templates::deck(0);
    let s = Rc::make_mut(&mut deck.slides[0]);
    let place = Place::new(0, 0, 30000, 30000);
    let shape = |id| Rc::new(Shape { id, place: Some(place), ..Shape::default() });
    let group = Shape {
        id: 10,
        place: Some(place),
        kind: Kind::Group { inner: place.area, shapes: vec![shape(75)] },
        ..Shape::default()
    };
    s.shapes = vec![shape(51), Rc::new(group), shape(92)];
    s.change.effect = Effect::Push(Way::Right);
    let mut effects = vec![Effect::None, Effect::Fade { black: false }, Effect::Zoom];
    for way in [Way::Left, Way::Right, Way::Up, Way::Down] {
        effects.extend([Effect::Fly(way), Effect::Wipe(way)]);
    }
    for (n, effect) in effects.into_iter().enumerate() {
        for part in [Part::In, Part::Out] {
            s.builds.push(Build {
                shape: if n % 2 == 0 { 92 } else { 51 },
                paragraph: None,
                part,
                effect,
                start: [Start::With, Start::After, Start::Click][s.builds.len() % 3],
                delay: n as u32 * 119,
                time: 351 + n as u32,
            });
        }
    }
    let fresh = reload(&deck);
    let first = &fresh.slides[0];
    assert_eq!(first.change, deck.slides[0].change);
    let mut expected = deck.slides[0].builds.clone();
    for build in &mut expected {
        build.shape = first.shapes[if build.shape == 92 { 2 } else { 0 }].id;
    }
    assert_eq!(first.builds, expected);
    let package = Package::open(write(&deck, None).unwrap(), &Limits::default()).unwrap();
    let xml = String::from_utf8(package.read("ppt/slides/slide1.xml").unwrap()).unwrap();
    assert!(xml.find("<p:transition").unwrap() < xml.find("<p:timing").unwrap());
    assert!(xml.contains("<p:tnLst>") && xml.contains("<p:seq"));
    assert!(xml.contains(r#"<p:spTgt spid="5""#));
}

fn external(elements: &str) -> Vec<u8> {
    let mut b = Builder::opc();
    let main = "ppt/presentation.xml";
    let slide = "ppt/slides/custom.xml";
    b.relate("", "officeDocument", main);
    let id = b.relate(main, "slide", slide);
    let ns = r#"xmlns:s="http://schemas.openxmlformats.org/presentationml/2006/main""#;
    let rel = r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    let xml = format!(
        r#"<s:presentation {ns} {rel}><s:sldIdLst><s:sldId id="256" r:id="{id}"/></s:sldIdLst></s:presentation>"#
    );
    b.add(main, "application/xml", xml.into_bytes());
    let xml = format!(
        r#"<s:sld {ns}><s:cSld><s:spTree><s:sp><s:nvSpPr>
        <s:cNvPr id="23" name="Title"/><s:cNvSpPr/><s:nvPr/>
        </s:nvSpPr><s:spPr/></s:sp></s:spTree></s:cSld>{elements}</s:sld>"#
    );
    b.add(slide, "application/xml", xml.into_bytes());
    b.finish().unwrap()
}

#[test]
fn import_uses_the_xml_namespace_and_the_direction_of_travel() {
    let bytes = external(
        r#"<s:transition xmlns:v="http://schemas.microsoft.com/office/powerpoint/2010/main" v:dur="581"
          advClick="false" advTm="3200"><s:push dir="d"/></s:transition>"#,
    );
    let (deck, _) = read(&bytes).unwrap();
    assert_eq!(
        deck.slides[0].change,
        Transition { effect: Effect::Push(Way::Down), time: 581, after: Some(3200), on_click: false }
    );
}

#[test]
fn unfamiliar_motion_has_a_specific_warning_and_passes_through_unchanged() {
    let generic = losses(&read(&external("")).unwrap().0);
    for elements in [
        "<s:transition><s:dissolve/></s:transition>",
        r#"<s:transition><s:cover dir="lu"/></s:transition>"#,
        "<s:timing><s:tnLst><s:audio/></s:tnLst></s:timing>",
    ] {
        let bytes = external(elements);
        let (deck, origin) = read(&bytes).unwrap();
        assert!(losses(&deck).iter().any(|l| !generic.contains(l)), "{elements}");
        assert!(write(&deck, Some(&origin)).unwrap() == bytes);
    }
}

#[test]
fn import_fade_reads_trigger_delay_and_child_duration() {
    let bytes = external(
        r#"<s:timing><s:tnLst><s:par><s:cTn id="1" nodeType="tmRoot" dur="indefinite">
        <s:childTnLst><s:seq><s:cTn id="2" nodeType="mainSeq"><s:childTnLst>
        <s:par><s:cTn id="3" presetClass="entr" presetID="10" nodeType="clickEffect">
        <s:stCondLst><s:cond delay="136"/></s:stCondLst>
        <s:childTnLst><s:animEffect filter="fade" transition="in">
        <s:cBhvr><s:cTn id="4" dur="890"/><s:tgtEl><s:spTgt spid="23"/></s:tgtEl></s:cBhvr>
        </s:animEffect></s:childTnLst></s:cTn></s:par></s:childTnLst></s:cTn></s:seq>
        </s:childTnLst></s:cTn></s:par></s:tnLst></s:timing>"#,
    );
    let (deck, _) = read(&bytes).unwrap();
    let fade = Build {
        shape: 23,
        paragraph: None,
        part: Part::In,
        effect: Effect::Fade { black: false },
        start: Start::Click,
        delay: 136,
        time: 890,
    };
    assert_eq!(deck.slides[0].builds, [fade]);
}

#[test]
fn alternate_transition_prefers_a_known_choice_and_warns_when_using_fallback() {
    let alternate = |effect| {
        let bytes = external(&format!(
            r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"
              xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main">
              <mc:Choice Requires="p14"><s:transition p14:dur="985">{effect}</s:transition></mc:Choice>
              <mc:Fallback><s:transition spd="med" advTm="3200"><s:fade thruBlk="1"/></s:transition></mc:Fallback>
            </mc:AlternateContent>"#
        ));
        read(&bytes).unwrap().0
    };
    let choice = alternate(r#"<s:wipe dir="r"/>"#);
    assert_eq!(
        choice.slides[0].change,
        Transition { effect: Effect::Wipe(Way::Right), time: 985, ..Transition::default() }
    );
    let fallback = alternate("<p14:flash/>");
    assert_eq!(
        fallback.slides[0].change,
        Transition { effect: Effect::Fade { black: true }, time: 1000, after: Some(3200), on_click: true }
    );
    assert!(losses(&fallback).iter().any(|l| !losses(&choice).contains(l)));
}

#[test]
fn unknown_choice_requirement_uses_the_fallback_even_with_a_known_tag() {
    let bytes = external(
        r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">
          <mc:Choice Requires="x" xmlns:x="urn:future"><s:transition><s:fade/></s:transition></mc:Choice>
          <mc:Fallback><s:transition><s:pull dir="u"/></s:transition></mc:Fallback>
        </mc:AlternateContent>"#,
    );
    let (deck, _) = read(&bytes).unwrap();
    assert_eq!(deck.slides[0].change.effect, Effect::Uncover(Way::Up));
    assert!(losses(&deck).iter().any(|l| matches!(l, libslides::Loss::Other(s) if s == "Slide transition")));
}

#[test]
fn unknown_choice_without_fallback_is_not_applied() {
    let bytes = external(
        r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">
          <mc:Choice Requires="x" xmlns:x="urn:future"><s:transition><s:fade/></s:transition></mc:Choice>
        </mc:AlternateContent>"#,
    );
    let (deck, _) = read(&bytes).unwrap();
    assert_eq!(deck.slides[0].change, Transition::default());
    assert!(losses(&deck).iter().any(|l| matches!(l, libslides::Loss::Other(s) if s == "Slide transition")));
}
