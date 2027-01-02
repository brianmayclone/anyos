//! Worlds that were saved long ago.

use libanysky::rules::land::BASE;
use libanysky::rules::{save, Command, Kind};

/// `v1.save` is from before the railway, `v2.save` from before the other isles,
/// `v3.save` from before crane ships, `v4.save` from before moods and wishes,
/// `v5.save` has a working makerspace and an ordinary gear shop before blueprints,
/// `v6.save` has a lamp and three houses at different distances, `v7.save` is a
/// town from before punched cards, `v8.save` from before rebuilding a house took time,
/// `v9.save` from before there were hills, `v8-large.save` a large town of that time.
const OLD: [&[u8]; 10] = [
    include_bytes!("saves/v1.save"), include_bytes!("saves/v2.save"), include_bytes!("saves/v3.save"), include_bytes!("saves/v4.save"), include_bytes!("saves/v5.save"),
    include_bytes!("saves/v6.save"), include_bytes!("saves/v7.save"), include_bytes!("saves/v8.save"), include_bytes!("saves/v9.save"), include_bytes!("saves/v8-large.save"),
];

#[test]
fn an_old_lamp_reaches_farther_as_soon_as_the_town_opens() {
    let mut w = save::read(OLD[5]).unwrap();
    let lamp = w.field(38, 32).building - 1;
    assert_eq!(w.building(lamp).unwrap().kind, Kind::BrassLamp);
    let again = save::read(&save::write(&mut w)).unwrap();
    // Version 6 stored 80, 84 and 100 points. Only the first house should gain points:
    // the second could see the lamp already and the third has reached the ceiling.
    for town in [&w, &again] {
        for (x, y, expected) in [(28, 32, 84), (35, 32, 84), (34, 24, 100)] {
            let house = town.field(x, y).building - 1;
            assert_eq!((town.decoration_bonus(house), town.building(house).unwrap().mood), (4, expected));
        }
    }
}

#[test]
fn worlds_of_older_versions_still_open() {
    for (n, bytes) in OLD.into_iter().enumerate() {
        let mut w = save::read(bytes).unwrap_or_else(|| panic!("save {}", n + 1));
        assert!(w.land.iter().all(|l| *l == BASE));
        assert!(w.plans.is_empty() && w.all().all(|(_, b)| b.plan.is_none()));
        let new = save::write(&mut w);
        let mut again = save::read(&new).expect("readable");
        assert_eq!(new, save::write(&mut again));
        w.advance(3_600_000);
        again.advance(3_600_000);
        assert_eq!(save::write(&mut w), save::write(&mut again));
    }
}

#[test]
fn everything_in_an_old_town_is_still_there() {
    let w = save::read(OLD[1]).unwrap();
    assert_eq!((w.crowns, w.people(1), w.people(2), w.all().count(), w.trains.len(), w.now), (989_274, 80, 48, 52, 1, 200_000));
    assert_eq!(w.stock[..15], [15, 89, 122, 14, 206, 157, 169, 148, 178, 184, 188, 171, 167, 174, 189]);
    assert!(w.stock[15..].iter().all(|n| *n == 0));
    // It goes on: carts drive, houses pay.
    let mut w = w;
    let earned = w.earned;
    w.advance(600_000);
    assert!(w.earned > earned && w.count(Kind::House) > 5);
}

/// `v10.save` is a large game with seasons, repairs and a newspaper from before
/// the hills. Its plots, goods and buildings keep their places.
#[test]
fn a_game_with_seasons_outlives_the_coming_of_hills() {
    let mut w = save::read(include_bytes!("saves/v10.save")).expect("version 10");
    assert!(w.count(Kind::House) > 0 && w.everyone().any(|b| b.kind == Kind::RepairShop));
    assert!(w.everyone().all(|b| !matches!(b.kind, Kind::Digger | Kind::Miller | Kind::Dredger | Kind::Weir | Kind::Screw)));
    for k in 0..w.isles.len() as u8 {
        w.visit(k);
        assert!(w.land.iter().all(|l| *l == BASE));
        assert_eq!(w.stock[libanysky::rules::Good::Spoil as usize], 0);
    }
    w.visit(0);
    // Loading shares steam and current anew, all else is as it was.
    let again = save::read(&save::write(&mut w)).expect("readable");
    assert!(w.stock == again.stock && w.all().map(|(n, b)| (n, b.kind, b.has, b.level)).eq(again.all().map(|(n, b)| (n, b.kind, b.has, b.level))));
    let earned = w.earned;
    w.advance(600_000);
    assert!(w.earned > earned);
}

/// Houses behind a scaffold came with version 9, before the hills.
#[test]
fn a_scaffold_outlives_the_coming_of_hills() {
    let mut w = save::read(include_bytes!("saves/v9.save")).expect("version 9");
    let begun: Vec<(u16, u8)> = w.all().filter(|(_, b)| b.raise.is_some()).map(|(n, b)| (n, b.level)).collect();
    assert!(!begun.is_empty());
    w.advance(180_000);
    for (n, level) in begun {
        let b = w.building(n).unwrap();
        assert!(b.raise.is_none() && b.level == level + 1);
    }
}

/// `v16.save` is an isle with a viaduct, a lift, a tunnel and work for all three
/// excavators, from before new land.
#[test]
fn earthworks_outlive_the_coming_of_new_land() {
    let mut w = save::read(include_bytes!("saves/v16.save")).expect("version 16");
    assert!(w.links.len() == 3 && !w.digs.is_empty() && w.fields.iter().all(|f| !f.made));
    assert!(w.stock[libanysky::rules::Good::Stone as usize] == 0 && !w.knows(libanysky::rules::research::Topic::Reclaim));
    let new = save::write(&mut w);
    let mut again = save::read(&new).expect("readable");
    assert!(new == save::write(&mut again) && again.digs == w.digs);
    w.advance(3_600_000);
    again.advance(3_600_000);
    assert!(save::write(&mut w) == save::write(&mut again));
}

/// `v17.save` has a yard in the middle of new land, from before the trucks.
#[test]
fn an_excavator_yard_becomes_a_construction_company_of_level_one() {
    use libanysky::rules::{earth::Task, haul::MATERIAL};
    let mut w = save::read(include_bytes!("saves/v17.save")).expect("version 17");
    assert!(w.count(Kind::Digger) > 0 && w.all().all(|(_, b)| b.kind != Kind::Digger || b.level == 1));
    let fill = w.digs.iter().find_map(|d| if let Task::Fill(f) = &d.task { Some(f.clone()) } else { None }).expect("an order for land");
    assert!(fill.trucks.is_empty() && fill.delivered == [0; 3]);
    let mut again = save::read(&save::write(&mut w)).expect("readable");
    assert_eq!(again.digs, w.digs);
    // What lay in the first field already comes back once.
    let before = MATERIAL.map(|g| w.stock[g as usize]);
    let n = w.digs.iter().position(|d| matches!(d.task, Task::Fill(_))).unwrap();
    w.run(Command::DropDig(n as u8)).unwrap();
    let back: i32 = MATERIAL.iter().zip(before).map(|(g, b)| w.stock[*g as usize] - b).sum();
    assert_eq!(back, i32::from(fill.spent));
    // It waited for soil. Once there is some, trucks bring the rest.
    again.stock[libanysky::rules::Good::Soil as usize] = 100;
    let (before, needs) = (MATERIAL.map(|g| again.stock[g as usize]), fill.needs());
    again.advance(600_000);
    assert!(again.digs.is_empty() && again.fields.iter().filter(|f| f.made).count() == fill.plots.len());
    for ((g, n), b) in needs.into_iter().zip(before) {
        assert_eq!(b - again.stock[g as usize], n as i32, "{g:?}");
    }
}

/// Chambers stood on four by four fields. Free ground makes them larger, a
/// road beside them stays and keeps them small.
#[test]
fn fusion_chambers_of_version_19_grow_where_there_is_room() {
    use libanysky::rules::{sites::Site, World};
    let sound = |w: &World, n: u16| {
        let b = w.building(n).unwrap();
        assert_eq!(w.fields.iter().filter(|f| f.building == n + 1).count() as i32, b.size()[0] * b.size()[1]);
        assert!(b.fields().all(|[x, y]| w.field(x, y).building == n + 1));
    };
    let old = include_bytes!("saves/v19-chamber.save");
    assert_eq!(old[6], 19);
    let mut w = save::read(old).expect("version 19");
    let launch = w.isle_at(Site::Launch).unwrap();
    w.visit(launch);
    let n = w.all().find(|(_, b)| b.kind == Kind::Fusion).unwrap().0;
    // The heart of the isle is in the way.
    let sound_again = |w: &mut World, size: [i32; 2]| {
        for w in [&save::read(&save::write(w)).unwrap(), &*w] {
            assert_eq!(w.building(n).unwrap().size(), size);
            sound(w, n);
        }
    };
    sound_again(&mut w, [4, 4]);
    // The same chamber on open ground between a road and a dock: there is
    // room to one side only.
    let (x, y) = (36, 36);
    for f in w.fields.iter_mut().filter(|f| f.building == n + 1) { f.building = 0; }
    for i in 0..16 { w.fields[libanysky::rules::island::index(x + i % 4, y + i / 4)].building = n + 1; }
    let b = w.buildings[n as usize].as_mut().unwrap();
    (b.x, b.y) = (x, y);
    sound_again(&mut w, [4, 4]);
    w.widen_chambers();
    sound_again(&mut w, [5, 5]);
}

/// `v19.save` is a town from before the dowser. Its stream never ends, and
/// veins lie below it as if they had always been there.
#[test]
fn an_old_isle_has_veins_of_its_own() {
    let mut w = save::read(include_bytes!("saves/v19.save")).expect("version 19");
    let (veins, count) = (w.springs.veins.clone(), w.all().count());
    assert!(count >= 3 && veins.len() >= 2 && veins.iter().all(|v| !v.found) && w.springs.beds.is_empty());
    assert!((0..w.fields.len()).all(|i| !w.runs_dry(i)));
    let mut again = save::read(&save::write(&mut w)).expect("readable");
    assert!(again.springs.veins == veins && again.all().count() == count);
    w.advance(3_600_000);
    again.advance(3_600_000);
    assert!(save::write(&mut w) == save::write(&mut again));
}
