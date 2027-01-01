//! The saved game behind Alt and "anysky" has to show everything there is.

use libanysky::rules::goals::trouble;
use libanysky::rules::lotse::Mode;
use libanysky::rules::research::TOPICS;
use libanysky::rules::ships::CLASSES;
use libanysky::rules::sites::{self, Site};
use libanysky::rules::space::Mission;
use libanysky::rules::{kinds, save, Command, Kind, World};

fn open() -> World {
    save::read(include_bytes!("../../../libs/libanysky/src/play/showcase.save")).expect("readable")
}
fn visit(w: &mut World, site: Site) {
    let k = w.isle_at(site).unwrap_or_else(|| panic!("nobody lives at {site:?}"));
    w.visit(k);
}
/// Parts of all buildings that stand still or are short of something.
fn idle(w: &mut World) -> (usize, usize, Vec<String>) {
    let (mut all, mut list) = (0, Vec::new());
    for site in sites::ALL {
        visit(w, site);
        all += w.all().count();
        list.extend(w.all().filter_map(|(n, b)| Some(format!("{site:?} {:?}: {:?}", b.kind, trouble(w, n)?))));
    }
    visit(w, Site::Home);
    (list.len(), all, list)
}

#[test]
fn every_isle_building_and_ship_is_there() {
    let mut w = open();
    for site in sites::ALL {
        visit(&mut w, site);
        let (tons, most) = w.weight();
        assert!(w.all().count() >= 30 && tons + 100 <= most, "{site:?}: {} buildings, {tons} of {most}", w.all().count());
        // Nothing stands where the player could not have put it.
        for (_, b) in w.all() {
            let s = b.kind.spec();
            let beside = |ground| b.around().any(|([x, y], _)| w.field(x, y).ground == ground);
            use libanysky::rules::island::Ground;
            assert!((!s.edge || beside(Ground::Sky)) && (!s.stream || beside(Ground::Water)) && s.only.is_none_or(|o| o == site), "{site:?}: {:?}", b.kind);
        }
    }
    for kind in kinds::ALL {
        assert!(w.everyone().any(|b| b.kind == kind), "no {kind:?}");
    }
    for class in CLASSES {
        assert!(w.ships.iter().flatten().any(|s| s.class == class), "no {class:?}");
    }
    assert!((1..=4).all(|l| w.everyone().any(|b| b.kind == Kind::House && b.level == l)));
    let (idle, all, list) = idle(&mut w);
    assert!(idle * 20 < all, "{idle} of {all}:\n{}", list.join("\n"));
}

#[test]
fn there_is_something_to_decide_everywhere() {
    let mut w = open();
    // Research, a wish, an invention, a feast, a better house, a plan nobody uses.
    assert!((1..TOPICS.len() as u32).contains(&w.known.count_ones()) && w.plans.len() == 2 && w.can_replace_plan(1) && !w.can_replace_plan(0));
    assert!(w.plea.is_some_and(|p| p.until > w.now + 300_000) && w.choices().len() == 3);
    w.run(Command::Grant).unwrap();
    w.run(Command::Invent(w.choices()[0])).unwrap();
    assert!(w.all().any(|(_, b)| b.raise.is_some()) && w.all().any(|(n, _)| w.can_upgrade(n).is_ok()));
    // Cards, old stacks, rules, tasks, drones between isles, belts, two trains.
    assert!(w.decks.iter().all(|d| !d.cards.is_empty()) && w.remembers(0) && w.can_recall().is_ok() && (1..6).all(|n| w.stack_found(n) && !w.remembers(n)));
    assert!(w.awake() && !w.rules.is_empty() && w.lotse.modes.contains(&Mode::Ask) && w.everyone().filter(|b| b.relay.is_some()).count() == 2);
    assert!(w.fields.iter().any(|f| f.item.is_some()) && w.crane_here(false).is_some());
    for site in [Site::Home, Site::Wreck] {
        visit(&mut w, site);
        assert!(w.trains.iter().flatten().any(|t| t.trips > 2), "no train at {site:?}");
    }
    // The satellite and the last ship wait for the player.
    visit(&mut w, Site::Launch);
    assert!(w.flights[Mission::Asteroid as usize].is_some());
    w.run(Command::Launch(Mission::Satellite)).unwrap();
    visit(&mut w, Site::Orbit);
    w.run(Command::Launch(Mission::Farship)).unwrap();
    w.advance(601_000);
    assert!(w.flew(Mission::Satellite) && w.ending > 0);
}

#[test]
fn it_keeps_going_without_the_player() {
    let mut w = open();
    for hour in 1..=2 {
        w.advance(3_600_000);
        let (idle, all, list) = idle(&mut w);
        println!("after {hour} h: {idle} of {all}, {} crowns, stock {:?}", w.crowns, w.stock);
        assert!(idle * 3 < all && w.crowns > 50_000, "after {hour} h, {idle} of {all}, {} crowns:\n{}", w.crowns, list.join("\n"));
    }
    let bytes = save::write(&mut w);
    // Loading shares steam and current anew, all else is as it was.
    let mut again = save::read(&bytes).unwrap();
    for site in sites::ALL {
        visit(&mut w, site);
        visit(&mut again, site);
        assert!(w.stock == again.stock && w.all().map(|(n, b)| (n, b.kind, b.has, b.done, b.level)).eq(again.all().map(|(n, b)| (n, b.kind, b.has, b.done, b.level))), "{site:?}");
    }
}
