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

/// A patch of sky surrounded by new rock is no way out for an airship.
fn open_sky(w: &World) -> Vec<bool> {
    use libanysky::rules::island::{index, inside, Ground, AROUND};
    let mut sky = vec![false; w.fields.len()];
    let mut todo = vec![[0, 0]];
    while let Some([x, y]) = todo.pop() {
        if !inside(x, y) || sky[index(x, y)] || w.field(x, y).ground != Ground::Sky {
            continue;
        }
        sky[index(x, y)] = true;
        todo.extend(AROUND.map(|[dx, dy]| [x + dx, y + dy]));
    }
    sky
}

#[test]
fn every_isle_building_and_ship_is_there() {
    let mut w = open();
    for site in sites::ALL {
        visit(&mut w, site);
        let (tons, most) = w.weight();
        assert!(w.all().count() >= 30 && tons + 100 <= most, "{site:?}: {} buildings, {tons} of {most}", w.all().count());
        if site != Site::Orbit {
            assert!(w.count(Kind::Dock) >= 2, "{site:?} has no spare trading berth");
        }
        let sky = open_sky(&w);
        // Nothing stands where the player could not have put it.
        for (_, b) in w.all() {
            let s = b.kind.spec();
            use libanysky::rules::island::{index, Ground};
            if s.edge {
                assert!(b.around().any(|([x, y], _)| sky[index(x, y)]), "{site:?}: {:?} {},{} cut off from the sky", b.kind, b.x, b.y);
            }
            assert!(!s.stream || b.around().any(|([x, y], _)| w.field(x, y).ground == Ground::Water), "{site:?}: {:?}", b.kind);
            assert!(s.only.is_none_or(|o| o == site), "{site:?}: {:?}", b.kind);
        }
    }
    for kind in kinds::ALL {
        assert!(w.everyone().any(|b| b.kind == kind), "no {kind:?}");
    }
    for class in CLASSES {
        assert!(w.ships.iter().flatten().any(|s| s.class == class), "no {class:?}");
    }
    assert!((1..=4).all(|l| w.everyone().any(|b| b.kind == Kind::House && b.level == l)));
    assert!((1..=4).all(|l| w.everyone().any(|b| b.kind == Kind::Digger && b.level == l)));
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
        if site == Site::Wreck {
            // Two consecutive ramps actually used by the train need rack rail.
            use libanysky::rules::{island::place, land::Lie};
            let ramp = |w: &World, i: u16| {
                let [x, y] = place(usize::from(i));
                matches!(w.lie(x, y), Lie::Ramp(_))
            };
            // A train waiting at a platform only keeps its own footprint.
            let crosses = (0..15).any(|_| {
                w.advance(1000);
                w.trains.iter().flatten().any(|t| t.way.windows(2).any(|p| ramp(&w, p[0]) && ramp(&w, p[1])))
            });
            assert!(crosses, "no train climbing the rack railway");
        }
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
        for site in sites::ALL {
            visit(&mut w, site);
            for (_, house) in w.all().filter(|(_, b)| b.kind == Kind::House) {
                // Every level needs the first two goods, water and food.
                assert_eq!(house.content & 3, 3, "{site:?}: house {},{} after {hour} h, stock {:?}", house.x, house.y, w.stock);
            }
        }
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

/// Screens report a depot even for drone flights and cranes. Check the
/// actual road search as well, including slopes and the cart range limit.
#[test]
fn every_door_opens_onto_a_served_street() {
    let mut w = open();
    let mut gaps = Vec::new();
    for site in sites::ALL {
        visit(&mut w, site);
        let mut served = vec![false; w.buildings.len()];
        for (_, depot) in w.all().filter(|(_, b)| b.kind == Kind::Depot) {
            for (client, _, _) in &depot.reach {
                served[usize::from(*client)] = true;
            }
        }
        for (n, b) in w.all().filter(|(_, b)| !b.kind.decoration()) {
            let door = b.around().any(|([x, y], side)| {
                side == (b.turn + 1) % 4
                    && w.field(x, y).top.road() && w.touches(x, y, side + 2)
            });
            if !door || b.kind != Kind::Depot && !served[usize::from(n)] {
                gaps.push(format!("{site:?} {:?} {},{}: door {door}, cart {}", b.kind, b.x, b.y, served[usize::from(n)]));
            }
        }
    }
    assert!(gaps.is_empty(), "{} gaps:\n{}", gaps.len(), gaps.join("\n"));
}

/// A road next to the machine alone does not mean a crew can get there.
/// Check the same trips as the player, before any crew is sent to work.
#[test]
fn crews_can_reach_machines_and_lines() {
    let mut w = open();
    let mut failures = Vec::new();
    for site in sites::ALL {
        visit(&mut w, site);
        assert!(w.all().any(|(n, b)| b.kind == Kind::RepairShop && w.repair_mode(n) == 1 && w.electric_service(n)), "{site:?}: no preventive service");
        let machines = w.all().map(|(n, _)| n).filter(|&n| w.maintainable(n));
        let sections = w.nets.iter().flat_map(|net| net.sections.iter().copied());
        for target in machines.chain(sections) {
            if let Err(e) = w.repair_eta(target) {
                failures.push(format!("{site:?} {} at {:?}: {e:?}", w.repair_label(target), w.repair_position(target)));
            }
        }
    }
    assert!(failures.is_empty(), "{} unreachable:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn carts_cross_the_hills_to_deliver_goods() {
    use libanysky::rules::links::Span;
    let mut w = open();
    for (site, span) in [(Site::Storm, Span::Tunnel), (Site::Wreck, Span::Viaduct), (Site::Archive, Span::Lift)] {
        visit(&mut w, site);
        let used = w.all().filter(|(_, b)| b.kind == Kind::Depot).flat_map(|(_, b)| &b.reach)
            .any(|(_, _, way)| w.on_links(way).iter().flatten().any(|l| l.span == span));
        assert!(used, "{site:?}: no cart route over {span:?}");
    }
}

#[test]
fn the_isles_make_and_ship_their_specialities() {
    use libanysky::rules::Good::*;
    use Kind::*;
    let mut w = open();
    for (site, industry, product) in [
        (Site::Spring, Acre, Grain), (Site::Glass, DustTrap, Quartz), (Site::Storm, Catcher, Scrap),
        (Site::Growth, Greenhouse, Herb), (Site::Archive, Salvage, Core), (Site::Launch, FuelShop, Fuel),
        (Site::Orbit, CrystalOven, Crystal), (Site::Wreck, Sorter, Steel),
    ] {
        visit(&mut w, site);
        for kind in kinds::ALL.into_iter().filter(|&kind| site.bonus(kind) > 1000) {
            assert!(w.count(kind) >= 2, "{site:?}: local bonus for {kind:?} goes to waste");
        }
        assert!(w.all().any(|(n, b)| b.kind == industry && b.on && w.way_to_depot(n).is_some()), "{site:?} {industry:?}");
        let exports = w.ships.iter().flatten().any(|s| {
            let direction = s.cargo[product as usize];
            direction > 0 && s.ends[usize::from(direction - 1)] == w.here && s.trips > 0
        });
        assert!(exports, "{site:?}: no export of {product:?}");
    }
}

#[test]
fn the_latest_equipment_is_already_in_use() {
    use Kind::*;
    let mut w = open();
    assert!(w.paper.press_on && w.paper.issues().next().is_some());
    assert!(w.all().any(|(n, b)| b.kind == Printworks && w.press_reach(n) > 0));
    assert!(w.all().any(|(n, b)| b.kind == ReadingBox && w.box_issue(n).is_some()));
    assert!(w.sky_proposal().is_some());
    assert!(w.all().any(|(_, b)| b.kind == Drones && (1..=4).all(|level| b.carts.iter().any(|c| c.drone_level == level))));
    visit(&mut w, Site::Spring);
    assert!(w.all().any(|(n, b)| b.kind == Acre && w.crop_status(n).rotate && w.crop_status(n).attachment == 1));
    visit(&mut w, Site::Growth);
    assert!(w.all().any(|(n, b)| b.kind == Acre && w.crop_status(n).auto && w.crop_status(n).current == 3));
    assert!(w.all().any(|(n, b)| b.kind == Pharmacy && w.crop_status(n).current == 1));
    // The pharmacy finishes its previous batch and may first need to make
    // medicine. Count real output, not supplies placed into the store.
    let spray = libanysky::rules::Good::Spray as usize;
    let made = w.made[spray];
    w.advance(120_000);
    assert!(w.made[spray] > made, "the pharmacy never produced crop spray");
}

#[test]
fn the_player_can_extend_the_power_and_steam_grid() {
    use libanysky::play::act::Tool;
    use libanysky::rules::island::{place, BURIED, HIGH, MEDIUM, PIPE, STATION, VOLTAGE};
    let mut w = open();
    assert!(w.fields.iter().any(|f| f.top.road() && f.above & BURIED != 0));
    for voltage in [MEDIUM, HIGH] {
        assert!(w.fields.iter().any(|f| f.above & (STATION | VOLTAGE) == STATION | voltage));
    }
    assert!(w.all().any(|(n, b)| b.kind == Kind::Wind && w.net_of(n, true).is_some_and(|net| net.loss > 0 && net.demand > 0)));
    // Having underground pipes in the file must also leave the tool usable.
    assert_eq!(Tool::SteamRoad.closed(&w), None);
    let [x, y] = (0..w.fields.len()).map(place).find(|&[x, y]| {
        w.steam_road_price(x, y).is_ok() && (0..4).any(|side| {
            let [a, b] = World::neighbour(x, y, side);
            w.field(a, b).top.road() && w.joins(x, y, side)
        })
    }).expect("room for another steam road");
    w.run(Command::SteamRoad { x, y }).unwrap();
    assert!(w.field(x, y).top.road());
    assert_eq!(w.field(x, y).above & (BURIED | PIPE), BURIED | PIPE);
}

#[test]
fn roads_climb_from_the_valley_on_every_rocky_isle() {
    use libanysky::rules::{island::{place, Ground}, land::{Lie, BASE}, relief::CLIMB};
    let mut w = open();
    for site in sites::ALL {
        visit(&mut w, site);
        if site == Site::Orbit {
            assert!(w.fields.iter().enumerate().filter(|(_, f)| f.ground == Ground::Deck).all(|(i, _)| {
                let [x, y] = place(i);
                w.corners(x, y) == [BASE; 4]
            }));
            continue;
        }

        // Count visible rock, not corners hidden under the clouds or a building.
        let mut heights = std::collections::BTreeSet::new();
        let mut ramps = 0;
        for (i, field) in w.fields.iter().enumerate() {
            let [x, y] = place(i);
            if field.ground == Ground::Rock && field.building == 0 {
                heights.extend(w.corners(x, y));
            }
            if field.top.road() && matches!(w.lie(x, y), Lie::Ramp(_)) {
                ramps += 1;
            }
        }
        assert!(heights.len() >= 4, "{site:?}: only {heights:?}");
        assert!(ramps >= usize::from(CLIMB), "{site:?}: {ramps} ramps");
        let high = w.all().any(|(n, b)| {
            matches!(b.kind, Kind::Wind | Kind::Solar) && w.floor(b) >= BASE + CLIMB
                && w.net_of(n, true).is_some_and(|net| net.demand > 0)
                && w.all().any(|(_, d)| d.kind == Kind::Depot && d.reach.iter().any(|r| r.0 == n))
        });
        assert!(high, "{site:?}: no cart route to the high ground");
    }
}

#[test]
fn spring_water_can_power_the_wheels_and_store_surplus_energy() {
    let mut w = open();
    visit(&mut w, Site::Spring);
    for (i, out) in w.drains() {
        assert!(out.is_some(), "trapped water at {:?}", libanysky::rules::island::place(i));
    }
    assert_eq!(w.count(Kind::WaterWheel), 4);
    for (n, wheel) in w.all().filter(|(_, b)| b.kind == Kind::WaterWheel) {
        assert!(wheel.fall > 0 && wheel.rate > 0 && w.net_of(n, true).is_some(),
            "unpowered water wheel at {},{}", wheel.x, wheel.y);
    }
    assert!(w.all().any(|(n, b)| b.kind == Kind::Screw && b.pool > 0 && b.charge > 0 && w.net_of(n, true).is_some()));
}

/// The isles are almost as large as the map allows, and still there is room.
#[test]
fn every_isle_is_large_and_has_free_plots() {
    use libanysky::rules::island::{index, Ground, SIDE};
    let mut w = open();
    for site in sites::ALL {
        visit(&mut w, site);
        // New land reaches from 4 to 60 at most.
        let land = w.fields.iter().filter(|f| f.ground != Ground::Sky).count();
        assert!(land * 100 >= 56 * 56 * 72, "{site:?}: {land} fields");
        // Level plots of four by four fields.
        let mut used = vec![false; w.fields.len()];
        let mut plots = 0;
        for y in 2..SIDE - 6 {
            for x in 2..SIDE - 6 {
                let fields = || (0..16).map(|i| index(x + i % 4, y + i / 4));
                if fields().all(|i| !used[i]) && w.can_build(Kind::HullShop, x, y, 0).is_ok() && w.can_build(Kind::HullShop, x, y + 2, 0).is_ok() {
                    fields().for_each(|i| used[i] = true);
                    plots += 1;
                }
            }
        }
        assert!(plots >= 8, "{site:?}: only {plots} free plots");
    }
}

/// New land lies at many heights, some of it carries buildings, and more of
/// it is being made while the player looks on.
#[test]
fn the_yards_have_built_land_at_many_heights() {
    use libanysky::rules::{earth::Task, island::{place, Ground}, land::{Lie, BASE, TOP}};
    let mut w = open();
    let (mut heights, mut tasks) = (std::collections::BTreeSet::new(), [0; 4]);
    for site in sites::ALL.into_iter().filter(|s| *s != Site::Orbit) {
        visit(&mut w, site);
        let made: Vec<u8> = (0..w.fields.len()).filter(|i| w.fields[*i].made).map(place).filter(|&[x, y]| w.lie(x, y) == Lie::Flat).map(|[x, y]| w.corners(x, y)[0]).collect();
        assert!(made.iter().any(|h| *h > BASE) && made.len() > 40, "{site:?}: {} level fields of new land", made.len());
        heights.extend(made);
        assert!(w.all().filter(|(_, b)| w.field(b.x, b.y).made).count() >= 3, "{site:?}: nothing stands on the new land");
        for dig in &w.digs {
            tasks[match dig.task { Task::Ground { .. } => 0, Task::Canal(_) => 1, Task::Tunnel(..) => 2, Task::Fill(_) => 3, Task::Bore(..) => continue }] += 1;
        }
    }
    assert!(heights.contains(&TOP) && heights.iter().any(|h| *h < BASE) && heights.len() >= 6, "{heights:?}");
    assert!(tasks.iter().all(|n| *n > 0), "levelling, canals, tunnels, new land under way: {tasks:?}");
    let decks = |w: &mut World, posts| sites::ALL.into_iter().filter(|s| *s != Site::Orbit).any(|s| { visit(w, s); w.fields.iter().any(|f| f.ground == Ground::Deck && f.posts == posts) });
    assert!(decks(&mut w, true) && decks(&mut w, false));
    // Everything ordered gets done without the player.
    w.advance(1_800_000);
    for site in sites::ALL {
        visit(&mut w, site);
        assert!(w.digs.is_empty(), "{site:?}: {} orders left", w.digs.len());
    }
    visit(&mut w, Site::Spring);
    assert!(w.all().filter(|(_, b)| b.kind == Kind::WaterWheel).all(|(_, b)| b.fall > 0), "the canal took the water from a wheel");
}

#[test]
fn a_pumped_stream_waters_the_fields_of_the_glass_works() {
    let mut w = open();
    visit(&mut w, Site::Glass);
    let (pump, b) = w.all().find(|(_, b)| b.kind == Kind::BeamPump).expect("no beam pump");
    assert!(b.runs() && w.drilled(b));
    assert!(w.all().filter(|(n, b)| b.kind == Kind::Acre && w.irrigated(*n)).count() >= 2);
    assert!(w.drinkers(pump).0.len() >= 2);
    for site in sites::ALL.into_iter().filter(|s| *s != Site::Orbit) {
        visit(&mut w, site);
        assert!(w.springs.veins.iter().any(|v| !v.found), "{site:?}: nothing left for the dowser");
    }
}

#[test]
fn vans_empty_the_bins_and_the_waste_gives_soil_and_current() {
    let mut w = open();
    for site in [Site::Home, Site::Growth] {
        visit(&mut w, site);
        let yards: Vec<u16> = w.all().filter(|(_, b)| b.kind == Kind::WasteYard).map(|(n, _)| n).collect();
        assert!(!yards.is_empty() && yards.iter().all(|n| w.round_of(*n).len() >= 10), "{site:?}");
        let sorted = w.waste.sorted;
        assert!(sorted > 0);
        let plant = w.all().find(|(_, b)| b.kind == Kind::WastePlant).expect("no waste power plant").0;
        assert!(w.net_of(plant, true).is_some() && w.way_to_depot(plant).is_some());
        w.advance(120_000);
        assert!(w.waste.sorted > sorted, "{site:?}");
        // Somebody sweeps what the vans were too late for.
        let (office, b) = w.council_here().expect("no town office");
        assert!(w.council_open() && w.sweep_yard().is_some() && w.council.swept > 0, "{office}");
        assert_eq!(b.level, if site == Site::Home { 2 } else { 1 });
    }
}
