//! The whole game with the rules of the player: no gifts, nothing for free.

mod bot;

use bot::{Bot, Step::*};
use libanysky::rules::goals::GOALS;
use libanysky::rules::goods::Good;
use libanysky::rules::kinds::Kind;
use libanysky::rules::research::Topic;
use libanysky::rules::ships::Class;
use libanysky::rules::sites::Site;
use libanysky::rules::space::Mission;
use libanysky::rules::World;

fn plan() -> Vec<bot::Step> {
    use Site::*;
    let home = |kind, n| Have(Home, kind, n);
    vec![
        home(Kind::Condenser, 1), home(Kind::Tank, 2), home(Kind::Kitchen, 1), home(Kind::House, 3), home(Kind::Press, 1), home(Kind::Catcher, 2),
        home(Kind::Boiler, 1), home(Kind::Sorter, 1), home(Kind::Foundry, 1), home(Kind::Dock, 1), home(Kind::GearShop, 1), home(Kind::Lab, 1),
        Study(Topic::Lift), Study(Topic::Workshops), home(Kind::Weaver, 1), home(Kind::Smith, 1), Study(Topic::Mechanics), home(Kind::Council, 1), Study(Topic::Belts), Study(Topic::BigCarts),
        Study(Topic::Cleaning), home(Kind::WasteYard, 1),
        Study(Topic::Turbines), Study(Topic::Tubes), home(Kind::DustTrap, 1), home(Kind::GlassWorks, 1), home(Kind::TubeShop, 1), home(Kind::Lab, 2),
        Study(Topic::ThirdCart), Study(Topic::Farming), Study(Topic::Airships), Study(Topic::Signals), home(Kind::RadioShop, 1), home(Kind::Bakery, 1), Study(Topic::Paving), home(Kind::Paver, 1), home(Kind::BusYard, 1),
        Study(Topic::Storage), home(Kind::SteamTank, 1), Study(Topic::Drones), home(Kind::Drones, 1),
        Study(Topic::Cores), home(Kind::CoreShop, 1), home(Kind::Yard, 1), Study(Topic::Healing), Settle(Growth),
        Line(Class::Freighter, Home, Growth, &[Good::Steel, Good::Glass, Good::Brass, Good::Food, Good::Gear], &[Good::Herb]),
        Have(Growth, Kind::Greenhouse, 1), home(Kind::Pharmacy, 1), Study(Topic::Lotse), home(Kind::Computer, 1), Study(Topic::Rockets),
        home(Kind::HullShop, 1), home(Kind::FuelShop, 1), home(Kind::SuitShop, 1), Settle(Launch),
        Line(Class::Freighter, Home, Launch, &[Good::Hull, Good::Fuel, Good::Tube, Good::Core, Good::Suit], &[]),
        Line(Class::Freighter, Home, Launch, &[Good::Steel, Good::Brass, Good::Gear, Good::Glass, Good::Food, Good::Quartz, Good::Medicine], &[]),
        Have(Launch, Kind::Pad, 1), Fly(Mission::Satellite, 1), Study(Topic::Orbitals), People(4, 20), Fly(Mission::Station, 1),
        Study(Topic::Synths), Study(Topic::Solar), Line(Class::Ferry, Launch, Orbit, &[Good::Hull, Good::Core, Good::Gear, Good::Brass, Good::Steel, Good::Glass, Good::Quartz, Good::Iridium], &[]),
        Have(Orbit, Kind::Solar, 4), Have(Orbit, Kind::Radiator, 1), Have(Orbit, Kind::SynthHall, 1), Have(Orbit, Kind::CrystalOven, 1),
        Fly(Mission::Asteroid, 2), Stock(Orbit, Good::Crystal, 30),
        Line(Class::Ferry, Launch, Orbit, &[Good::Fuel, Good::Suit, Good::Medicine, Good::Core, Good::Hull], &[]),
        People(4, 40), Fly(Mission::Farship, 1),
    ]
}

/// How long it takes a player who thinks once in ten seconds.
fn plays(name: &str, world: impl Fn() -> World) {
    follows(name, world, plan());
}
/// One piece of steel less at the beginning moves the end by hours, to either
/// side: among hills this player gets stuck or is late in about half of all
/// games, with thieves or without. So they may begin again, with the same limits.
fn follows(name: &str, world: impl Fn() -> World, plan: Vec<bot::Step>) -> World {
    let mut failed = Vec::new();
    for less in 0..5 {
        let mut w = world();
        w.stock[Good::Steel as usize] -= less;
        match attempt(w, plan.clone()) {
            Ok(w) => return w,
            Err(why) => failed.push(format!("{less} steel less: {why}")),
        }
        println!("{name}, {}", failed[failed.len() - 1]);
    }
    panic!("{name}: {failed:#?}");
}
fn attempt(w: World, plan: Vec<bot::Step>) -> Result<World, String> {
    let steps = plan.clone();
    let mut bot = Bot::new(w, plan);
    // Who plans no office wants nothing of the kind.
    bot.private = !steps.iter().any(|s| matches!(s, Have(_, Kind::Council, _)));
    let done = bot.play(12);
    if std::env::var("LOG").is_ok() {
        bot.log.iter().for_each(|l| println!("{l}"));
    }
    let when = |title: &str| bot.reached.iter().find(|r| GOALS[r.0].title == title).map_or(u64::MAX, |r| r.1 / 60);
    for (n, t) in &bot.reached {
        println!("{:>3} h {:02} min  {}", t / 3600, t / 60 % 60, GOALS[*n].title);
    }
    if !done { return Err(format!("ends at step {} of {}: {:?}", bot.at, steps.len(), steps[bot.at])); }
    // The beginning must not drag, and the end must not come too soon.
    for (title, limits) in [("Das erste Getriebe", 0..30), ("Mechaniker ausbilden", 0..70), ("Zu neuen Inseln", 0..240), ("Das Fernschiff", 300..600)] {
        if !limits.contains(&when(title)) { return Err(format!("{title} after {} min", when(title))); }
    }
    Ok(bot.w)
}

#[test]
fn from_the_first_drop_to_the_farship() {
    plays("flat world 1", || World::plain(1));
}
#[test]
fn the_same_in_another_world() {
    plays("flat world 4", || World::plain(4));
}
#[test]
fn over_hills() {
    plays("world 1", || World::new(1));
}
#[test]
fn over_other_hills() {
    // Not every isle is kind to this player: with few level fields it runs out of money.
    plays("world 10", || World::new(10));
}
#[test]
fn without_any_building_for_everybody() {
    // No office, no school, no yard for the waste: the stars are for everybody.
    let public = |s: &bot::Step| matches!(s, Have(_, kind, _) if libanysky::rules::annals::PUBLIC.contains(kind));
    let w = follows("private world", || World::plain(1), plan().into_iter().filter(|s| !public(s)).collect());
    assert_eq!(w.public_costs().count(), 0);
}
