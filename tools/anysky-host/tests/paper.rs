//! Stories must be the same after a long absence, including their clickable ads.

use libanysky::rules::paper::{self, Story};
use libanysky::rules::pleas::Plea;
use libanysky::rules::weather::DAY;
use libanysky::rules::{save, Command, Good, World};

#[test]
fn archive_is_bounded_and_the_next_edition_survives_loading() {
    let mut a = World::new(17);
    a.paper.name = "Dampf & Wolken".into();
    a.paper.column = 2;
    a.paper.press_on = true;
    a.advance(DAY - 1);
    assert_eq!(a.paper.number, 0);
    let mut b = save::read(&save::write(&mut a)).unwrap();
    a.catch_up(DAY * 15 + 1);
    for _ in 0..15 {
        b.advance(DAY);
    }
    b.advance(1);
    assert_eq!(a.paper, b.paper);
    assert_eq!(a.paper.number, 16);
    assert_eq!(a.paper.issues().next().unwrap().people, a.settlers(1));
    assert_eq!(a.paper.issues().count(), 12);
    assert_eq!(a.paper.issues().next().unwrap().number, 16);
    assert_eq!(a.paper.delivered, 0);
    let bytes = paper::encode(&a.paper);
    assert_eq!(paper::decode(&bytes), Some(a.paper.clone()));
    assert!(paper::decode(&bytes[..bytes.len() - 1]).is_none());
}

#[test]
fn a_classified_leads_to_the_original_house_and_a_real_follow_up() {
    // A settled neighbourhood from before the paper had an archive.
    let mut w = save::read(include_bytes!("saves/v6.save")).unwrap();
    assert!(w.paper.latest.is_empty());
    let house = w.field(28, 32).building - 1;
    let plea = Plea { house, what: 1, until: w.now + 600_000 };
    w.plea = Some(plea);
    let ad = w.paper_ad().unwrap();
    assert_eq!(ad.plea, plea);
    w.stock[Good::Steel as usize] = 10;
    w.run(Command::Grant).unwrap();
    assert!(w.paper_ad().is_none());
    w.advance(DAY);
    let report = w.paper.latest.last().unwrap().lead.unwrap();
    assert_eq!(report.site, ad.site);
    assert!(matches!(report.story, Story::Festival(1, _)));
}

#[test]
fn demolished_house_cannot_redirect_a_classified() {
    let mut w = save::read(include_bytes!("saves/v6.save")).unwrap();
    let house = w.field(28, 32).building - 1;
    let b = w.building(house).unwrap();
    let (x, y) = (b.x, b.y);
    w.plea = Some(Plea { house, what: 1, until: w.now + 600_000 });
    let ad = w.paper_ad().unwrap();
    w.run(Command::Clear { x, y }).unwrap();
    assert!(w.paper_plea(ad.site).is_none());
}

#[test]
fn the_optional_press_spends_only_one_bundle_per_day() {
    let mut w = save::read(include_bytes!("saves/v5.save")).unwrap();
    assert!(w.paper_workshop());
    w.stock[Good::Cloth as usize] = 1;
    w.paper.press_on = true;
    w.advance(DAY * 2);
    assert_eq!(w.paper.delivered, 1);
    assert_eq!(w.stock[Good::Cloth as usize], 0);
}

#[test]
fn the_makerspace_notice_keeps_the_classifieds_issue_number() {
    use libanysky::rules::{goods, research, Kind};

    // The first household request for seed 6 comes on the first morning.
    // The makerspace repeats the notice after the edition has gone to press.
    let mut w = World::plain(6);
    w.known = (1 << research::COUNT) - 1;
    w.stock = [100; goods::COUNT];
    w.paper.press_on = true;
    for (kind, x) in [(Kind::Makerspace, 25), (Kind::House, 28), (Kind::House, 30), (Kind::House, 32)] {
        w.run(Command::Build { kind, x, y: 26, turn: 0 }).unwrap();
        if kind == Kind::House {
            let house = w.field(x, 26).building - 1;
            w.buildings[house as usize].as_mut().unwrap().people = 10;
        }
    }
    w.advance(DAY);
    assert_eq!(w.paper.delivered, 1);
    let issue = w.paper.issues().next().unwrap();
    let ad = issue.ad.unwrap();
    let number = issue.number;
    assert_ne!(number, 0);
    w.run(Command::Grant).unwrap();
    w.advance(DAY);
    assert_eq!(w.paper.issues().next().unwrap().lead.unwrap().story, Story::Festival(ad.plea.what, number));
}
