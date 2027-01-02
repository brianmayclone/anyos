//! What people throw away: bins, the van, sorting, compost and current.

use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::{index, Ground};
use libanysky::rules::research::TOPICS;
use libanysky::rules::waste::{bin, EACH, HEAP, LOAD, TOWN};
use libanysky::rules::{save, Command, Kind, World};

const MINUTE: u64 = 60_000;

/// An empty isle of rock where everything is known and nothing is lacking.
fn island() -> World {
    let mut w = World::plain(7);
    w.known = (1 << TOPICS.len()) - 1;
    w.crowns = 1_000_000;
    w.stock = [400; goods::COUNT];
    w.stock[Good::Organic as usize] = 0;
    w.stock[Good::Residue as usize] = 0;
    w.stock[Good::Soil as usize] = 0;
    w.anywhere = true;
    for y in 1..50 {
        for x in 1..50 {
            w.fields[index(x, y)].ground = Ground::Rock;
        }
    }
    w
}
fn build(w: &mut World, kind: Kind, x: i32, y: i32) -> u16 {
    w.run(Command::Build { kind, x, y, turn: 0 }).unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
    w.field(x, y).building - 1
}
fn road(w: &mut World, x: i32, y: i32) {
    w.run(Command::Road { x, y }).unwrap_or_else(|e| panic!("road {x} {y}: {e:?}"));
}
/// Houses along two streets, `mechanics` of them of the second level, all full.
/// The yard, the compost works, the power plant and the depot lie at the same streets.
fn town(houses: usize, mechanics: usize) -> World {
    let mut w = island();
    for y in [20, 28] {
        for x in 3..46 { road(&mut w, x, y); }
    }
    for y in 21..28 { road(&mut w, 3, y); road(&mut w, 45, y); }
    build(&mut w, Kind::Depot, 4, 21);
    let [a, b] = Kind::House.spec().size;
    let spots = (0..14).flat_map(|k| [20 - b, 21, 28 - b, 29].map(|y| [12 + k * a, y]));
    for (k, [x, y]) in spots.take(houses).enumerate() {
        let n = build(&mut w, Kind::House, x, y);
        w.buildings[n as usize].as_mut().unwrap().level = 1 + u8::from(k < mechanics);
    }
    full(&mut w);
    w
}
fn full(w: &mut World) {
    for b in w.buildings.iter_mut().flatten().filter(|b| b.kind == Kind::House) {
        b.people = libanysky::rules::people::beds(b.level);
    }
    for g in [Good::Water, Good::Food, Good::Briquette, Good::Cloth, Good::Tool] {
        w.stock[g as usize] = 400;
    }
}
fn people(w: &World) -> u32 {
    w.all().filter(|(_, b)| b.kind == Kind::House).map(|(_, b)| u32::from(b.people)).sum()
}
/// Everything that was thrown away is somewhere.
fn balance(w: &World) {
    let s = &w.waste;
    let there: u64 = s.bins.values().chain(s.raw.values()).map(|n| u64::from(*n)).sum::<u64>() + s.vans.values().map(|v| u64::from(v.load)).sum::<u64>();
    let streets = u64::from(w.council.loose) + w.council.heaps.len() as u64 * 1000;
    assert_eq!(s.made, there + streets + s.lost + s.over + s.sorted);
}
fn run(w: &mut World, minutes: u64) {
    for _ in 0..minutes {
        full(w);
        w.advance(MINUTE);
        balance(w);
    }
}

#[test]
fn small_settlements_have_no_bins_and_full_ones_never_hold_more_than_six_minutes() {
    let mut w = town(2, 0);
    assert!(people(&w) < TOWN);
    run(&mut w, 3);
    assert!(w.waste.bins.is_empty() && w.waste.made == 0);
    let mut w = town(6, 1);
    let all = people(&w);
    run(&mut w, 3);
    assert!(w.waste.made.abs_diff(u64::from(all * EACH * 6)) <= u64::from(all * EACH) && w.waste.lost == 0);
    run(&mut w, 10);
    assert!(!w.council.heaps.is_empty());
    for (n, b) in w.all().filter(|(_, b)| b.kind == Kind::House) {
        assert_eq!(w.waste.bins[&n], bin(b.level));
        assert_eq!(w.bin_fill(n), 1000);
    }
}

#[test]
fn three_hundred_people_give_sixty_kilowatts_and_seven_pieces_of_soil() {
    let mut w = town(27, 5);
    let all = people(&w);
    assert!((295..=305).contains(&all), "{all}");
    build(&mut w, Kind::WasteYard, 4, 29);
    let works = build(&mut w, Kind::Composter, 8, 29);
    let plant = build(&mut w, Kind::WastePlant, 8, 21);
    let depot = build(&mut w, Kind::Depot, 8, 17);
    assert!(w.way_to_depot(works).is_some() && w.way_to_depot(plant).is_some() && depot > 0);
    w.run(Command::Cable { x: 11, y: 21 }).unwrap();
    // The way from the bins to the ovens fills first.
    run(&mut w, 15);
    let (soil, lost, over) = (w.stock[Good::Soil as usize], w.waste.lost, w.waste.over);
    let mut power = 0;
    for _ in 0..30 * 60 {
        w.advance(1000);
        power += w.net_of(plant, true).unwrap().supply;
        if w.now % MINUTE == 0 { full(&mut w); }
    }
    balance(&w);
    let (kw, per) = (f64::from(power) / 1800.0, f64::from(w.stock[Good::Soil as usize] - soil) / 30.0);
    println!("{kw:.1} kW, {per:.2} soil, lost {} over {}", w.waste.lost - lost, w.waste.over - over);
    assert!((57.0..=63.0).contains(&kw) && (7.1..=7.9).contains(&per), "{kw:.1} kW, {per:.2} soil");
    assert!(w.waste.lost == lost && w.waste.over == over);
}

#[test]
fn the_plant_burns_without_anybody_who_needs_the_current() {
    let mut w = town(8, 3);
    let plant = build(&mut w, Kind::WastePlant, 8, 21);
    w.stock[Good::Residue as usize] = 40;
    run(&mut w, 8);
    assert!(w.stock[Good::Residue as usize] < 15, "{}", w.stock[Good::Residue as usize]);
    // A lamp goes out as soon as the fire does.
    w.run(Command::Cable { x: 11, y: 21 }).unwrap();
    w.stock[Good::Residue as usize] = 1;
    let mut seen = [false; 2];
    for _ in 0..120 {
        w.advance(1000);
        let burns = w.building(plant).unwrap().work.is_some();
        assert_eq!(w.net_of(plant, true).unwrap().supply > 0, burns);
        seen[usize::from(burns)] = true;
    }
    assert!(seen == [true; 2], "{seen:?}");
}

#[test]
fn compost_works_take_algae_until_there_is_enough_organic_waste() {
    let mut w = town(8, 2);
    let works = build(&mut w, Kind::Composter, 8, 21);
    w.stock[Good::Algae as usize] = 300;
    w.stock[Good::Organic as usize] = 7;
    run(&mut w, 5);
    assert_eq!(w.stock[Good::Organic as usize], 7);
    assert!(w.stock[Good::Algae as usize] < 300 && w.stock[Good::Soil as usize] > 5);
    w.stock[Good::Organic as usize] = 30;
    run(&mut w, 2);
    let algae = |w: &World| w.stock[Good::Algae as usize] + i32::from(w.building(works).unwrap().has[0]);
    assert!(w.recipe(works).unwrap().takes[0].0 == Good::Organic);
    // Nothing is thrown away when the recipe changes.
    let before = w.stock[Good::Algae as usize];
    run(&mut w, 2);
    assert_eq!(w.stock[Good::Algae as usize], before);
    run(&mut w, 8);
    assert!(w.stock[Good::Organic as usize] == 0 && w.recipe(works).unwrap().takes[0].0 == Good::Algae && algae(&w) < before);
    assert_eq!(w.made[Good::Soil as usize], w.stock[Good::Soil as usize] as u64 + u64::from(w.building(works).unwrap().done[0]) + w.all().flat_map(|(_, b)| &b.carts).filter_map(|c| c.load).filter(|l| l.0 == Good::Soil).map(|l| u64::from(l.1)).sum::<u64>());
}

#[test]
fn a_heap_that_is_too_high_goes_over_the_edge_and_never_stops_the_van() {
    let mut w = town(26, 3);
    let yard = build(&mut w, Kind::WasteYard, 4, 29);
    // Nobody takes the sorted waste away.
    w.stock[Good::Organic as usize] = 100_000;
    w.stock[Good::Residue as usize] = 100_000;
    let depot = w.field(4, 21).building as usize - 1;
    w.buildings[depot].as_mut().unwrap().on = false;
    let mut most = 0;
    for _ in 0..90 {
        run(&mut w, 1);
        most = most.max(w.waste.raw.get(&yard).copied().unwrap_or(0));
        assert!(most <= HEAP && w.waste.vans.values().all(|v| v.load <= LOAD));
    }
    if w.building(yard).unwrap().work.is_none() {
        assert!(w.waste.over > 0);
    }
}

#[test]
fn the_plant_gets_its_waste_even_if_nobody_wants_compost() {
    let mut w = town(26, 3);
    let yard = build(&mut w, Kind::WasteYard, 4, 29);
    let plant = build(&mut w, Kind::WastePlant, 8, 21);
    w.run(Command::Cable { x: 11, y: 21 }).unwrap();
    // The depot is full of organic waste.
    w.stock[Good::Organic as usize] = 100_000;
    run(&mut w, 30);
    let over = w.waste.over;
    let mut power = 0;
    for _ in 0..10 * 60 {
        w.advance(1000);
        power += w.net_of(plant, true).unwrap().supply;
    }
    balance(&w);
    assert!(w.waste.over > over && w.building(yard).unwrap().done[0] >= 7);
    assert!(power / 600 > 45, "{} kW", power / 600);
}

#[test]
fn nothing_is_doubled_when_yards_houses_and_roads_go_in_the_middle_of_a_tour() {
    for step in 0..24 {
        let mut w = town(20, 3);
        let yard = build(&mut w, Kind::WasteYard, 4, 29);
        run(&mut w, 4);
        w.advance(step * 5_000);
        balance(&w);
        let house = w.waste.vans.get(&yard).and_then(|v| v.to);
        // The road is cut right behind the van, then mended.
        w.run(Command::Clear { x: 14, y: 28 }).unwrap();
        w.run(Command::Clear { x: 14, y: 20 }).unwrap();
        run(&mut w, 3);
        road(&mut w, 14, 28);
        run(&mut w, 3);
        assert!(w.waste.vans.values().all(|v| !v.stuck), "{step}");
        if let Some(n) = house {
            let b = w.building(n).unwrap();
            let (x, y) = (b.x, b.y);
            w.run(Command::Clear { x, y }).unwrap();
            balance(&w);
            build(&mut w, Kind::House, x, y);
        }
        run(&mut w, 2);
        let copy = save::read(&save::write(&mut w)).expect("readable");
        assert!(copy.waste.bins == w.waste.bins && copy.waste.vans == w.waste.vans && copy.waste.raw == w.waste.raw);
        w.run(Command::Clear { x: 4, y: 29 }).unwrap();
        balance(&w);
        assert!(w.waste.vans.is_empty() && w.waste.raw.is_empty());
        run(&mut w, 2);
        let yard = build(&mut w, Kind::WasteYard, 4, 29);
        run(&mut w, 3);
        assert!(w.waste.vans.contains_key(&yard) || w.waste.raw.contains_key(&yard), "{step}");
    }
}

#[test]
fn eight_hours_at_once_are_the_same_as_in_parts_and_with_loading_between() {
    let make = || {
        let mut w = town(20, 4);
        build(&mut w, Kind::WasteYard, 4, 29);
        build(&mut w, Kind::Composter, 8, 29);
        build(&mut w, Kind::WastePlant, 8, 21);
        w
    };
    let (mut a, mut b, mut c) = (make(), make(), make());
    a.advance(8 * 60 * MINUTE);
    for k in 0..96 {
        b.advance(5 * MINUTE);
        // Uneven parts, so that loading comes in the middle of tours.
        c.advance(if k % 2 == 0 { 5 * MINUTE - 7_300 } else { 5 * MINUTE + 7_300 });
        c = save::read(&save::write(&mut c)).expect("readable");
    }
    balance(&a);
    assert!(a.waste.sorted > 0 && save::write(&mut a) == save::write(&mut b));
    assert!(a.now == c.now && a.waste.bins == c.waste.bins && a.waste.made == c.waste.made && a.stock == c.stock);
}

/// `v20.save` is a town from before the bins. They begin empty.
#[test]
fn an_old_town_begins_with_empty_bins() {
    let mut w = save::read(include_bytes!("saves/v20.save")).expect("version 20");
    assert!(people(&w) >= TOWN && w.waste.bins.is_empty() && w.waste.made == 0);
    let mut again = save::read(&save::write(&mut w)).expect("readable");
    w.advance(3_600_000);
    again.advance(3_600_000);
    assert!(w.waste.made > 0 && save::write(&mut w) == save::write(&mut again));
    balance(&w);
}

/// Whatever is changed in a file, it is refused or stays sound.
#[test]
fn a_damaged_van_is_refused() {
    let mut w = town(20, 3);
    build(&mut w, Kind::WasteYard, 4, 29);
    run(&mut w, 4);
    while w.waste.vans.is_empty() { w.advance(1000); }
    let bytes = save::write(&mut w);
    assert!(save::read(&bytes).is_some());
    // Without its van the event has nobody, and without the event the van never arrives.
    let vans = core::mem::take(&mut w.waste.vans);
    assert!(save::read(&save::write(&mut w)).is_none());
    w.waste.vans = vans;
    for spoil in 0..5 {
        let van = w.waste.vans.values_mut().next().unwrap();
        let old = van.clone();
        match spoil {
            0 => van.load = LOAD + 1,
            1 => van.until += 1,
            2 => van.route[0] = 0,
            3 => van.times.iter_mut().for_each(|t| *t += 1),
            _ => van.stuck = true,
        }
        assert!(save::read(&save::write(&mut w)).is_none(), "{spoil}");
        *w.waste.vans.values_mut().next().unwrap() = old;
    }
}
