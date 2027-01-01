//! The calendar advances in game time, also when the player is away.

use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::{Ground, SIDE};
use libanysky::rules::people::NEEDS;
use libanysky::rules::research::TOPICS;
use libanysky::rules::{save, Command, Kind, World};

const MINUTE: u64 = 60_000;
const SEASON: u64 = 10 * MINUTE;

fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap();
    w.field(x, y).building - 1
}

#[test]
fn each_boundary_belongs_to_the_new_season_even_across_new_year() {
    let mut w = World::plain(19);
    for (i, speed) in [1150, 1000, 1100, 1000, 1150].into_iter().enumerate() {
        assert_eq!((w.season_index(), w.season_elapsed(), w.season_speed()), (i as u64, 0, speed));
        w.advance(SEASON - 1);
        assert_eq!((w.season_index(), w.season_elapsed()), (i as u64, SEASON - 1));
        w.advance(1);
    }
}

#[test]
fn existing_towns_get_a_whole_first_spring_when_loaded() {
    let mut w = save::read(include_bytes!("saves/v2.save")).unwrap();
    let migrated_at = w.now;
    assert!(migrated_at > 0);
    assert_eq!((w.season_index(), w.season_elapsed()), (0, 0));
    w.advance(SEASON - 1);
    let mut again = save::read(&save::write(&mut w)).unwrap();
    assert_eq!(again.season_origin, migrated_at);
    assert_eq!((again.season_index(), again.season_elapsed()), (0, SEASON - 1));
    again.advance(1);
    assert_eq!((again.season_index(), again.season_elapsed()), (1, 0));
}

#[test]
fn summer_water_and_winter_fuel_are_charged_to_connected_households() {
    let mut w = World::plain(3);
    w.stock = [400; goods::COUNT];
    let home = build(&mut w, Kind::House, SIDE / 2 - 5, SIDE / 2);
    let b = w.buildings[home as usize].as_mut().unwrap();
    b.level = 2;
    b.people = 16;
    // Include fractions left on the household bill. Ten beats at full occupancy.
    for (i, water, fuel) in [(0, 16_000, 8000), (1, 17_600, 8000), (2, 16_000, 8000), (3, 16_000, 10_000)] {
        w.advance(i * SEASON + MINUTE - w.now);
        let bill = |w: &World, good: Good| {
            let i = NEEDS.iter().position(|t| t.0 == good).unwrap();
            w.stock[good as usize] * 1000 - w.building(home).unwrap().hunger[i] as i32
        };
        let before = [Good::Food, Good::Water, Good::Briquette].map(|g| bill(&w, g));
        w.advance(5 * MINUTE);
        let after = [Good::Food, Good::Water, Good::Briquette].map(|g| bill(&w, g));
        assert_eq!(before, [after[0] + 16_000, after[1] + water, after[2] + fuel]);
    }
}

/// Two working fields, fuel and water stored on site, no road to the depot.
/// Clear the harvest after each sample so the store never blocks a new crop.
fn farm() -> (World, u16, u16, u16) {
    let mut w = World::plain(1);
    for f in &mut w.fields {
        f.ground = Ground::Rock;
    }
    w.known = (1 << TOPICS.len()) - 1;
    w.crowns = 100_000;
    w.stock = [300; goods::COUNT];
    w.anywhere = true;
    let yard = build(&mut w, Kind::TractorYard, 20, 20);
    let first = build(&mut w, Kind::Acre, 25, 20);
    let second = build(&mut w, Kind::Acre, 25, 25);
    for n in [yard, first, second] {
        w.buildings[n as usize].as_mut().unwrap().has[0] = 900;
    }
    w.run(Command::Road { x: 2, y: 2 }).unwrap();
    w.anywhere = false;
    (w, yard, first, second)
}

#[test]
fn the_same_field_can_recover_without_medicine_or_a_new_tractor() {
    let (mut w, _, field, other) = farm();
    for (season, percent) in [100, 90, 70, 50].into_iter().enumerate() {
        w.advance(season as u64 * SEASON + 2 * MINUTE - w.now);
        assert!(w.building(field).unwrap().done[0] > 0);
        assert_eq!(w.crop_status(field).yield_percent, percent);
        for n in [field, other] {
            w.buildings[n as usize].as_mut().unwrap().done = [0; 2];
        }
        if season == 2 {
            let before = w.stock[Good::Spray as usize];
            w.run(Command::Crop { building: other, action: 5 }).unwrap();
            assert!(w.run(Command::Crop { building: other, action: 5 }).is_err());
            assert_eq!(w.stock[Good::Spray as usize], before - 1);
            assert_eq!(w.crop_status(other).yield_percent, 90);
            assert_eq!(w.crop_status(field).yield_percent, 70);
        }
    }
    // The field has already been sown, changing the plan must not cure it today.
    w.run(Command::Crop { building: field, action: 1 }).unwrap();
    assert_eq!(w.crop_status(field).yield_percent, 50);
    w.advance(SEASON);
    assert_eq!(w.crop_status(field).yield_percent, 100);
    assert_eq!(w.crop_status(field).current, 1);
}

#[test]
fn rotation_wear_and_newspapers_survive_a_year_away() {
    let (mut w, yard, a, b) = farm();
    w.ideas |= 1 << libanysky::rules::ideas::SEEDER;
    w.run(Command::Crop { building: yard, action: 1 }).unwrap();
    w.run(Command::Crop { building: yard, action: 4 }).unwrap();
    let tower = build(&mut w, Kind::Observatory, 40, 20);
    w.advance(SEASON - 30_001);
    w.run(Command::Telescope { building: tower, action: libanysky::rules::observatory::UPGRADE }).unwrap();
    w.advance(30_000);
    let bytes = save::write(&mut w);
    let mut away = save::read(&bytes).unwrap();
    assert_eq!(save::write(&mut away), bytes);
    let elapsed = 4 * SEASON + 1;
    assert_eq!(away.catch_up(elapsed), elapsed);
    w.advance(1);
    for _ in 0..4 {
        w.advance(SEASON - 13);
        w.advance(13);
    }
    assert_eq!(w.season_index(), 5);
    assert_eq!(w.scope(tower).level, 2);
    assert_eq!(w.scope(tower), away.scope(tower));
    assert_ne!(w.crop_status(a).current, w.crop_status(b).current);
    assert!(w.condition(yard) < 100, "the tractor worked through the grace period");
    assert_eq!(w.condition(yard), away.condition(yard));
    assert_eq!(w.stock, away.stock);
    assert_eq!(w.made, away.made);
    assert_eq!(w.farming, away.farming);
    assert_eq!(w.paper, away.paper);
    assert_eq!(w.paper.latest.len(), (w.now / libanysky::rules::weather::DAY) as usize);
}

#[test]
fn loading_between_the_storm_front_and_the_weather_tick_does_not_cancel_damage() {
    use libanysky::rules::research::Topic;
    let mut w = World::plain(7);
    w.known = ((1u64 << TOPICS.len()) - 1) & !(1 << Topic::Shield as u32);
    w.fields[libanysky::rules::island::index(4, 5)].ground = Ground::Rock;
    w.run(Command::Cable { x: 4, y: 5 }).unwrap();
    let anchor = w.nets.iter().find(|net| net.power).unwrap().sections[0];
    for _ in 0..24 {
        let (begin, end, strength) = w.next_storm().unwrap();
        if strength >= 2 && begin % 5000 < 4999 && begin % 5000 > 0 {
            w.advance(begin + 1 - w.now);
            assert!(w.forecast_damage(anchor) > 0);
            let before = w.condition(anchor);
            let mut other = save::read(&save::write(&mut w)).unwrap();
            w.advance(5000);
            other.advance(5000);
            assert!(w.condition(anchor) < before);
            assert_eq!(w.maintenance, other.maintenance);
            return;
        }
        w.advance(end + 5000 - w.now);
    }
    panic!("no suitable front");
}
