//! A game to try everything in: all isles are settled, every kind of building
//! stands somewhere and works, and whatever the player can decide waits for an
//! answer. `play/showcase.save` is made from it, see the step `showcase`.

mod districts;
mod features;
mod hills;
mod routes;

use libanysky::rules::bench::Design;
use libanysky::rules::cards::{Card, Sign, What};
use libanysky::rules::goods::{Good, ALL};
use libanysky::rules::island::{index, inside, place, Ground, Top, BURIED, CABLE, PIPE, SIDE, STATION, VOLTAGE};
use libanysky::rules::land::{self, BASE};
use libanysky::rules::lotse::{Mode, Rule};
use libanysky::rules::people::beds;
use libanysky::rules::pleas::{Feast, Plea, FEAST};
use libanysky::rules::research::{Topic, TOPICS};
use libanysky::rules::ships::Class;
use libanysky::rules::sites::Site;
use libanysky::rules::space::Mission;
use libanysky::rules::trade::{Deal, Order};
use libanysky::rules::weather::DAY;
use libanysky::rules::world::Building;
use libanysky::rules::{Command, Kind, World};
use Kind::*;

const M: i32 = SIDE / 2;

/// Fields between two buildings, 0 if they touch.
fn apart(a: &Building, b: &Building) -> i32 {
    let gap = |a: i32, la: i32, b: i32, lb: i32| (b - a - la).max(a - b - lb).max(0);
    let ([aw, ah], [bw, bh]) = (a.size(), b.size());
    gap(a.x, aw, b.x, bw).max(gap(a.y, ah, b.y, bh))
}
fn rich(w: &mut World) {
    w.crowns = 1_000_000;
    w.stock = w.stock.map(|n| n.max(400));
}
/// What has to work here.
fn must(w: &mut World, command: Command) {
    rich(w);
    if let Err(e) = w.run(command) {
        panic!("{:?}: {command:?}: {e:?}", w.site);
    }
}
fn pass(w: &mut World, seconds: u64) {
    for _ in 0..seconds.div_ceil(10) {
        for k in 0..w.isles.len() as u8 {
            w.visit(k);
            w.crowns = 1_000_000;
            // Neither empty nor full, so that everybody has something to do.
            let room = w.room();
            w.stock = w.stock.map(|n| n.clamp(room * 2 / 5, room * 7 / 10));
        }
        w.visit(0);
        w.advance(10_000);
    }
}

/// More rock around an isle. The sky behind its quay stays open.
fn widen(w: &mut World, r: f32) {
    let quay = w.site != Site::Home && w.site != Site::Orbit;
    let orbit = w.site == Site::Orbit;
    let stream: Vec<i32> = (0..SIDE).filter(|x| (0..SIDE).any(|y| w.field(*x, y).ground == Ground::Water)).collect();
    let first = (0..SIDE).find(|y| (0..SIDE).any(|x| w.field(x, *y).ground == Ground::Water));
    let source: Vec<i32> = first.map_or(Vec::new(), |y| stream.iter().copied().filter(|x| w.field(*x, y).ground == Ground::Water).collect());
    for i in 0..w.fields.len() {
        let [x, y] = place(i);
        let (dx, dy) = ((x - M) as f32 + 0.5, (y - M) as f32 + 0.5);
        let a = dy.atan2(dx);
        let edge = if orbit { r } else { r + 1.3 * (a * 3.0).sin() + 0.8 * (a * 7.0 + 1.0).cos() };
        let far = if orbit { dx.abs().max(dy.abs()).max((dx.abs() + dy.abs()) * 0.72) } else { (dx * dx + dy * dy).sqrt() };
        if far >= edge || !(5..SIDE - 5).contains(&x) || !(5..SIDE - 5).contains(&y) || (quay && x >= M + 11 && (M - 2..M + 7).contains(&y)) {
            continue;
        }
        let f = &mut w.fields[i];
        if f.ground == Ground::Sky {
            f.ground = if orbit { Ground::Deck } else if first.is_some_and(|y0| y < y0) && source.contains(&x) { Ground::Water } else { Ground::Rock };
            f.level = BASE;
        }
    }
}

/// The first row of fields below the step of an isle with a stream.
const STEP: i32 = 24;

/// The lake feeds a stream that turns west before the heart. The rock we
/// added around the settlement would otherwise trap the entire lower reach.
fn step(w: &mut World) {
    let bend = STEP + 1;
    let bank = (0..SIDE).find(|&x| w.field(x, bend).ground == Ground::Water).expect("no spring");
    for x in (0..bank).rev() {
        let f = &mut w.fields[index(x, bend)];
        if f.ground == Ground::Sky {
            break;
        }
        f.ground = Ground::Water;
    }
    // A rock lip around the source stops the upper lake from emptying
    // backwards into the sky before it ever reaches the first wheel.
    for y in 1..STEP {
        for x in 1..SIDE - 1 {
            if w.field(x, y).ground != Ground::Water { continue; }
            for side in 0..4 {
                let [a, b] = World::neighbour(x, y, side);
                let f = &mut w.fields[index(a, b)];
                if f.ground == Ground::Sky {
                    f.ground = Ground::Rock;
                }
            }
        }
    }
    // Three terraces carry the mill race to the western rim. The road on
    // the south bank crosses each ramp at right angles to the contours.
    let height = |x: i32, y: i32| {
        let drops = [20, 18, 16].into_iter().filter(|&edge| x <= edge).count() as u8;
        BASE + u8::from(y <= STEP) - drops
    };
    for y in 0..land::ROW {
        for x in 0..land::ROW {
            w.land[land::corner(x, y)] = height(x, y);
        }
    }
    for (i, f) in w.fields.iter_mut().enumerate() {
        let [x, y] = place(i);
        f.level = height(x, y + 1);
    }
    assert!(w.drains().iter().all(|d| d.1.is_some()), "the spring needs an outlet");
}
/// A screw beside the step, and a weir in the north whose lake it fills.
fn waterworks(w: &mut World) {
    fn spots(w: &World, kind: Kind) -> impl Iterator<Item = Building> + '_ {
        (2..SIDE - 2).flat_map(|y| (2..SIDE - 2).map(move |x| (x, y))).filter_map(move |(x, y)| {
            let mut b = Building::new(kind, x, y, 0);
            b.turn = facing(w, &b)?;
            fits(w, &b).then_some(b)
        })
    }
    let both = |w: &World, b: &Building| [BASE, BASE + 1].iter().all(|l| b.around().any(|([x, y], _)| { let f = w.field(x, y); f.ground == Ground::Water && f.level == *l }));
    let screw = spots(w, Screw).find(|b| both(w, b)).expect("no room for a screw");
    must(w, Command::Build { kind: Screw, x: screw.x, y: screw.y, turn: screw.turn });
    // Reserve the four working falls before the weir floods more plots.
    let falls: Vec<_> = w.drains().into_iter().filter_map(|(i, side)| {
        let [x, y] = place(i);
        let [a, b] = World::neighbour(x, y, side?);
        let next = w.field(a, b);
        (next.ground == Ground::Water && next.level < w.fields[i].level).then_some([a, b])
    }).collect();
    for at in falls {
        let Some(wheel) = spots(w, WaterWheel).find(|b| b.around().any(|(p, _)| p == at)) else { continue };
        must(w, Command::Build { kind: WaterWheel, x: wheel.x, y: wheel.y, turn: wheel.turn });
    }
    assert_eq!(w.count(WaterWheel), 4, "missing a working water wheel");
    let weir = spots(w, Weir).filter(|b| b.y < STEP).max_by_key(|b| w.basin(b).len()).expect("no room for a weir");
    must(w, Command::Build { kind: Weir, x: weir.x, y: weir.y, turn: weir.turn });
    Plan { split: 27 }.put(w, &[(Pump, 2)]);
}

/// Road, pipe and cable from field to field, over whatever track is there.
fn street(w: &mut World, [x0, y0]: [i32; 2], [x1, y1]: [i32; 2]) {
    for y in y0..=y1 {
        for x in x0..=x1 {
            let f = &mut w.fields[index(x, y)];
            if f.ground != Ground::Sky && f.building == 0 {
                f.top = if f.top.rail() { Top::Crossing } else { Top::Road };
                f.above = PIPE | CABLE;
                // Only the central avenue has steam pipes under the pavement.
                if y == M + 2 {
                    f.above |= BURIED;
                }
            }
        }
    }
}

struct Plan {
    /// Houses stand left of this column, loud machines at the right of it.
    split: i32,
}

/// Turn the entrance towards a road without changing the footprint. The
/// unturned front looks south. Prefer a side along the whole facade.
fn facing(w: &World, b: &Building) -> Option<u8> {
    let [width, depth] = b.size();
    let mut frontage = [0; 4];
    for ([x, y], side) in b.around() {
        if w.field(x, y).top.road() {
            frontage[usize::from((side + 3) % 4)] += 1;
        }
    }
    (0..4u8).filter(|&turn| (width == depth || turn % 2 == b.turn % 2) && frontage[usize::from(turn)] > 0)
        .max_by_key(|&turn| frontage[usize::from(turn)])
}

/// The sandbox bypasses the coast rule. Keep it and leave power-hungry
/// machines off service roads without lines. High-voltage poles cannot feed
/// machines directly. The normal placement check also guards bridge clearance.
fn fits(w: &World, b: &Building) -> bool {
    let [bw, bh] = b.size();
    if b.x < 2 || b.y < 2 || b.x + bw > SIDE - 2 || b.y + bh > SIDE - 2 {
        return false;
    }
    if b.fields().any(|[x, y]| {
        let f = w.field(x, y);
        f.building != 0 || f.top != Top::Free || f.above != 0 || matches!(f.ground, Ground::Sky | Ground::Water)
    }) {
        return false;
    }
    let beside = |test: fn(u8) -> bool| b.around().any(|([x, y], _)| test(w.field(x, y).above));
    let coast = || b.around().any(|([x, y], _)| w.field(x, y).ground == Ground::Sky);
    (!b.kind.spec().edge || coast())
        && (!b.kind.joins(true) || beside(|flags| flags & (CABLE | STATION | VOLTAGE) == CABLE))
        && (!b.kind.joins(false) || beside(|flags| flags & PIPE != 0))
        && w.can_build(b.kind, b.x, b.y, b.turn).is_ok()
}

impl Plan {
    /// How bad this place is for it, `None` if it must not be there.
    fn price(&self, w: &World, b: &Building) -> Option<i32> {
        let mid = b.x + b.size()[0] / 2;
        let used = b.around().filter(|([x, y], _)| { let f = w.field(*x, *y); f.building > 0 || f.top != Top::Free }).count() as i32;
        let near = |kind: Kind| w.all().any(|(_, o)| o.kind == kind && apart(o, b) <= 8);
        let homes = || w.all().filter(|(_, o)| o.kind == House);
        let worse = if b.kind == Depot {
            // Every depot dispatches its own carts. Cover a new district
            // instead of queueing the whole fleet at the central crossroads.
            let gap = w.all().filter(|(_, o)| o.kind == Depot).map(|(_, o)| apart(o, b)).min().unwrap_or(0);
            (11 - gap).max(0) * 20
        } else if b.kind == House {
            if mid >= self.split || w.all().any(|(_, o)| o.kind.loud() && apart(o, b) <= 3) {
                return None;
            }
            [Tavern, Bath, Makerspace, Cinema, Observatory].into_iter().take([1, 3, 4, 5][usize::from(b.level) - 1]).filter(|k| !near(*k)).count() as i32 * 400
        } else if b.kind.loud() {
            // Makers are loud but the houses must be able to come.
            let first = if b.kind == Makerspace { self.split } else { self.split + 3 };
            if b.x < first + i32::from(b.kind == Makerspace) * 3 || homes().any(|(_, o)| apart(o, b) <= 3) {
                return None;
            }
            (b.x - first) * if b.kind == Makerspace { 20 } else { 0 }
        } else if b.kind.leisure() {
            (mid - (self.split - 5)).abs() * 20 + if near(b.kind) { 400 } else { 0 }
        } else if b.kind.decoration() || matches!(b.kind, School | Playground | Kindergarten) {
            let all = homes().count() as i32;
            (all - homes().filter(|(_, o)| apart(o, b) <= b.kind.reach()).count() as i32) * 10 + if near(b.kind) { 400 } else { 0 }
        } else {
            (self.split + 2 - mid).max(0) * 20
        };
        let middle = (b.y - M).abs() + (b.x - M).abs();
        Some(worse + middle - used * 4)
    }

    fn find(&self, w: &World, kind: Kind, level: u8) -> Option<Building> {
        let mut best: Option<(i32, Building)> = None;
        for turn in 0..=u8::from(kind.size(0) != kind.size(1)) {
            for y in 2..SIDE - 2 {
                for x in 2..SIDE - 2 {
                    let mut b = Building::new(kind, x, y, turn);
                    b.level = level;
                    if let Some(turn) = facing(w, &b) {
                        b.turn = turn;
                    } else if !kind.decoration() {
                        continue;
                    }
                    if !fits(w, &b) {
                        continue;
                    }
                    let Some(price) = self.price(w, &b) else { continue };
                    if best.as_ref().is_none_or(|o| price < o.0) {
                        best = Some((price, b));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    fn try_put(&self, w: &mut World, kind: Kind, level: u8) -> Option<u16> {
        let b = self.find(w, kind, level)?;
        rich(w);
        w.run(Command::Build { kind, x: b.x, y: b.y, turn: b.turn }).unwrap_or_else(|e| panic!("{kind:?} at {},{}: {e:?}", b.x, b.y));
        let n = w.field(b.x, b.y).building - 1;
        features::recipe(w, n, kind);
        let recipe = w.recipe(n);
        let new = w.buildings[usize::from(n)].as_mut().unwrap();
        if kind == House {
            (new.level, new.people) = (level, beds(level));
        }
        if let Some(r) = recipe {
            // Shelves are full from the start.
            r.takes.iter().enumerate().for_each(|(i, t)| new.has[i] = (t.1 * 4).max(4));
        }
        if matches!(kind, SteamTank | Battery) {
            new.charge = 5000;
        }
        if kind == House { w.birth(n); }
        Some(n)
    }
    fn put(&self, w: &mut World, list: &[(Kind, usize)]) {
        for &(kind, count) in list {
            for _ in 0..count {
                if self.try_put(w, kind, 1).is_none() {
                    println!("{:?}: no room for {kind:?}", w.site);
                }
            }
        }
    }
    /// So many houses of each level, the best ones get the best places.
    fn homes(&self, w: &mut World, count: [usize; 4]) {
        for level in (1..=4u8).rev() {
            for _ in 0..count[usize::from(level) - 1] {
                if self.try_put(w, House, level).is_none() {
                    println!("{:?}: no room for a house", w.site);
                }
            }
        }
    }
    /// Whatever is still free gets something nice or useful.
    fn fill(&self, w: &mut World, kinds: &[Kind]) {
        let (mut n, mut failed) = (0, 0);
        while failed < kinds.len() && n < 8 * kinds.len() {
            let (tons, most) = w.weight();
            // Room for what the player wants to build.
            if tons + 180 > most {
                break;
            }
            failed = if self.try_put(w, kinds[n % kinds.len()], 1).is_some() { 0 } else { failed + 1 };
            n += 1;
        }
    }
}

fn first(w: &World, kind: Kind) -> u16 {
    w.all().find(|(_, b)| b.kind == kind).unwrap_or_else(|| panic!("{:?}: no {kind:?}", w.site)).0
}

/// Condenser, splitter, tanks and presses that work with belts alone.
fn belts(w: &mut World) {
    for y in 7..=16 {
        for x in 10..34 {
            w.fields[index(x, y)].ground = Ground::Rock;
        }
    }
    // A service road around the belts leaves both branches intact.
    street(w, [11, 8], [23, 8]);
    street(w, [11, 8], [11, 16]);
    street(w, [11, 16], [33, 16]);
    must(w, Command::Build { kind: Depot, x: 30, y: 13, turn: 0 });
    for (kind, x, y) in [(Condenser, 12, 12), (Tank, 18, 9), (Tank, 18, 14), (Press, 22, 9), (Press, 22, 14)] {
        must(w, Command::Build { kind, x, y, turn: 0 });
    }
    must(w, Command::Splitter { x: 16, y: 12, to: 0 });
    let mut lay = |list: &[(i32, i32, u8)]| list.iter().for_each(|&(x, y, to)| must(w, Command::Belt { x, y, to }));
    lay(&[(14, 12, 0), (15, 12, 0), (16, 11, 3), (16, 10, 0), (17, 10, 0), (16, 13, 1), (16, 14, 0), (17, 14, 0)]);
    lay(&[(20, 10, 0), (21, 10, 0), (20, 14, 0), (21, 14, 0), (24, 10, 0), (25, 10, 1), (25, 11, 1)]);
    lay(&(17..29).map(|x| (x, 12, 0)).chain([(29, 12, 1), (29, 13, 0)]).chain((24..30).map(|x| (x, 14, 0))).collect::<Vec<_>>());
}

/// Track below the street at `y`, with a depot and a factory at opposite ends.
fn railway(w: &mut World, y: i32, [x0, x1]: [i32; 2], large: bool) {
    let track = y + 4;
    for y in y..=track + 3 {
        for x in x0..=x1 {
            let f = &mut w.fields[index(x, y)];
            if f.ground == Ground::Sky {
                f.ground = Ground::Rock;
            }
        }
    }
    if !large {
        // The rack railway on Wreck climbs two steps in a row. Both
        // platforms and the level crossing stay on the valley floor.
        for y in track - 2..=track + 3 {
            for x in M - 4..=M + 2 {
                let rise = (x - (M - 4)).min(M + 2 - x).min(y - track + 2).min(track + 3 - y);
                w.land[land::corner(x, y)] = BASE + rise as u8;
            }
        }
    }
    (x0..=x1).for_each(|x| must(w, Command::Rail { x, y: track }));
    for (kind, x, y) in [(Depot, x0 + 1, y + 1), (Station, x0 + 5, y + 2), (Station, x1 - 6, y + 2), (Condenser, x1 - 8, track + 1), (Tank, x1 - 5, track + 1), (Press, x1 - 2, track + 1)] {
        must(w, Command::Build { kind, x, y, turn: 0 });
    }
    // Keep the platforms accessible from the road. A level crossing leads
    // repair crews to the factory row behind the freight station.
    street(w, [x0 + 5, y], [x0 + 5, y + 1]);
    street(w, [x1 - 6, y + 1], [x1, y + 1]);
    street(w, [x1, y], [x1, track + 3]);
    street(w, [x1 - 8, track + 3], [x1, track + 3]);
    let station = w.field(x0 + 5, y + 2).building - 1;
    must(w, Command::Train { station, large });
}

/// Streets six fields apart leave room for two rows of buildings each.
fn grid(w: &mut World, rows: &[i32], columns: &[i32]) {
    for y in rows {
        street(w, [0, *y], [SIDE - 1, *y]);
    }
    for x in columns {
        street(w, [*x, rows[0]], [*x, rows[rows.len() - 1]]);
    }
    // A street can resume behind a quay or on a separate tip of rock.
    // Do not offer such a disconnected fragment as frontage to the planner.
    let mut seen = vec![false; w.fields.len()];
    let mut open = vec![[M, M + 2]];
    while let Some([x, y]) = open.pop() {
        let i = index(x, y);
        if seen[i] || !w.fields[i].top.road() {
            continue;
        }
        seen[i] = true;
        for side in 0..4 {
            let [a, b] = World::neighbour(x, y, side);
            if inside(a, b) && w.joins(x, y, side) {
                open.push([a, b]);
            }
        }
    }
    for (field, connected) in w.fields.iter_mut().zip(seen) {
        if field.top.road() && !connected {
            field.top = if field.top.rail() { Top::Rail } else { Top::Free };
            field.above = 0;
        }
    }
    // Turn the landing party and the transport buildings already in place.
    for i in 0..w.buildings.len() as u16 {
        if let Some(turn) = w.building(i).and_then(|b| facing(w, b)) {
            w.buildings[usize::from(i)].as_mut().unwrap().turn = turn;
        }
    }
}

const ORNAMENTS: [(Kind, usize); 5] = [(AviatorStatue, 1), (AutomatonStatue, 1), (SteamFountain, 2), (ClockColumn, 2), (BrassLamp, 3)];
const LEISURE: [(Kind, usize); 5] = [(Tavern, 1), (Bath, 1), (Cinema, 1), (Observatory, 1), (Makerspace, 1)];

fn home(w: &mut World) {
    widen(w, 27.0);
    belts(w);
    railway(w, 46, [14, 50], true);
    grid(w, &[16, 22, 28, 34, 40, 46], &[11, 21, 38, 50]);
    street(w, [44, 10], [44, 40]);
    street(w, [38, 10], [38, 16]);
    street(w, [39, 10], [49, 10]);
    street(w, [24, 53], [44, 53]);
    street(w, [24, 46], [24, 53]);
    street(w, [55, 22], [55, 40]);
    let p = Plan { split: 24 };
    p.put(w, &[(Yard, 1), (Dock, 7), (Catcher, 4)]);
    p.put(w, &LEISURE);
    p.put(w, &LEISURE);
    p.homes(w, [30, 5, 4, 3]);
    features::power(w);
    w.design("Kupferfink", Design { kind: GearShop, boiler: 1, gears: 2, tubes: 0, board: 1 }).unwrap();
    w.design("Stille Trude", Design { kind: TubeShop, boiler: 0, gears: 0, tubes: 2, board: 2 }).unwrap();
    let b = p.find(w, GearShop, 1).expect("no room for the plan");
    must(w, Command::BuildPlan { plan: 0, x: b.x, y: b.y, turn: b.turn });
    p.put(w, &ORNAMENTS);
    p.put(w, &[(Fusion, 1), (TractorYard, 1), (Acre, 1), (Depot, 9), (Lab, 3), (Computer, 3), (SynthHall, 2), (BusYard, 1), (Paver, 1), (RepairShop, 1)]);
    p.put(w, &[(Boiler, 6), (ElectricBoiler, 9), (Turbine, 1), (Lifter, 13), (SteamTank, 3), (Battery, 2), (Wind, 2), (Solar, 2)]);
    p.put(w, &[(RadioShop, 1), (Pharmacy, 1), (SuitShop, 1), (HullShop, 1), (FuelShop, 1), (Bakery, 1), (Drones, 2), (Puncher, 1), (Reader, 1), (SmallReader, 1)]);
    p.put(w, &[(Condenser, 24), (Tank, 20), (Kitchen, 12), (Press, 6), (Sorter, 2), (Foundry, 2), (Weaver, 1), (DustTrap, 2), (GlassWorks, 1), (TubeShop, 1), (CoreShop, 1)]);
    features::farming(w);
    p.put(w, &[(School, 1), (Playground, 1), (Kindergarten, 1)]);
}

/// What stands on the other isles.
fn colony(w: &mut World, site: Site) {
    let k = w.isle_at(site).unwrap_or_else(|| panic!("nobody has settled at {site:?}"));
    w.visit(k);
    districts::streets(w);
    let p = Plan { split: 27 };
    p.put(w, &[(Depot, 1), (Dock, if site == Site::Launch { 2 } else { 1 })]);
    districts::industry(w, &p);
    p.put(w, &LEISURE);
    let homes = match site {
        Site::Launch => [14, 3, 3, 2],
        Site::Wreck => [15, 3, 2, 1],
        _ => [13, 3, 2, 1],
    };
    p.homes(w, homes);
    p.put(w, &ORNAMENTS);
    let lifters = if matches!(site, Site::Spring | Site::Storm | Site::Growth) { 3 } else { 4 };
    let boilers = match site {
        Site::Spring | Site::Growth => 4,
        Site::Wreck => 6,
        _ => 5,
    };
    p.put(w, &[(BusYard, 1), (Paver, 1), (RepairShop, 1), (Lifter, lifters), (Boiler, boilers), (Turbine, 1)]);
    districts::utilities(w, &p);
    routes::build(w);
    features::farming(w);
}

fn orbit(w: &mut World) {
    w.visit(w.isle_at(Site::Orbit).expect("no station"));
    widen(w, 15.0);
    grid(w, &[22, 28, 34, 40, 46], &[26, 38]);
    let p = Plan { split: 0 };
    p.put(w, &[(Radiator, 5), (Depot, 1), (SynthHall, 3), (Solar, 9), (CrystalOven, 3), (RepairShop, 1), (Computer, 1), (Battery, 2), (TubeShop, 1), (Lab, 1), (FuelShop, 1), (Radiator, 2), (Solar, 5)]);
}

fn ships(w: &mut World) {
    let at = |w: &World, site| w.isle_at(site).unwrap();
    use Good::*;
    let lines: [(Class, Site, &str, u8, u8, &[(Good, u8)]); 10] = [
        (Class::Freighter, Site::Spring, "Eiserne Berta", 4, 1, &[(Steel, 1), (Gear, 1), (Bread, 2), (Grain, 2), (Flax, 2), (Water, 2)]),
        (Class::Courier, Site::Glass, "Kolibri", 5, 3, &[(Brass, 1), (Glass, 2), (Quartz, 2), (Tube, 2)]),
        (Class::Freighter, Site::Growth, "Kräuterliese", 2, 5, &[(Glass, 1), (Brass, 1), (Herb, 2), (Medicine, 2), (Spray, 2), (Cloth, 2), (Algae, 2), (Briquette, 2)]),
        (Class::Freighter, Site::Launch, "Sternenträger", 7, 2, &[(Steel, 1), (Core, 1), (Quartz, 1), (Medicine, 1), (Food, 1), (Water, 1)]),
        (Class::Courier, Site::Archive, "Flinke Feder", 1, 4, &[(Tool, 1), (Core, 2)]),
        (Class::Freighter, Site::Wreck, "Alte Trude", 0, 6, &[(Briquette, 2), (Scrap, 1), (Steel, 2), (Alloy, 2), (Gear, 2)]),
        (Class::Freighter, Site::Storm, "Gegenwind", 4, 6, &[(Tool, 1), (Scrap, 2), (Brass, 2)]),
        (Class::Liner, Site::Launch, "Morgenröte", 6, 7, &[]),
        (Class::Scout, Site::Storm, "Wetterfrosch", 3, 1, &[]),
        (Class::Crane, Site::Spring, "Dicker Anton", 6, 4, &[]),
    ];
    w.visit(0);
    for (n, (class, to, name, paint, crest, cargo)) in lines.into_iter().enumerate() {
        let (ship, to) = (n as u16, at(w, to));
        must(w, Command::Ship { class, to });
        w.christen(ship, name);
        must(w, Command::Dress { ship, paint, crest });
        cargo.iter().for_each(|&(good, way)| must(w, Command::Cargo { ship, good, way }));
        if n % 3 == 0 {
            must(w, Command::Improve { ship });
        }
    }
    w.visit(at(w, Site::Launch));
    let (ship, to) = (lines.len() as u16, at(w, Site::Orbit));
    must(w, Command::Ship { class: Class::Ferry, to });
    w.christen(ship, "Himmelsleiter");
    for (good, way) in [(Iridium, 1), (Quartz, 1), (Hull, 1), (Fuel, 1), (Core, 1), (Medicine, 1), (Suit, 1), (Crystal, 2)] {
        must(w, Command::Cargo { ship, good, way });
    }
}

/// Drones between two isles, punched cards, plans, rules and tasks for LOTSE.
fn orders(w: &mut World) {
    w.visit(0);
    let spring = w.isle_at(Site::Spring).unwrap();
    let tower = first(w, Drones);
    must(w, Command::Relay { building: tower, order: Some((spring, Good::Tool)) });
    w.visit(spring);
    let tower = first(w, Drones);
    must(w, Command::Relay { building: tower, order: Some((0, Good::Bread)) });
    w.visit(0);

    let surplus = (w.room() * 4 / 5) as u16;
    let good = |good, above, level| Sign { what: What::Good(good), above, level };
    let sign = |what, above| Sign { what, above, level: 0 };
    for (deck, when, and, kind, on) in [
        (0, good(Good::Food, true, surplus), None, Kitchen, false),
        (0, good(Good::Steel, false, 60), None, HullShop, false),
        (0, sign(What::Storm, true), None, TubeShop, false),
        (1, good(Good::Radio, true, surplus), Some(sign(What::Storm, false)), RadioShop, false),
        (1, sign(What::Night, true), Some(good(Good::Quartz, true, surplus)), DustTrap, false),
    ] {
        must(w, Command::Punch { deck, n: u8::MAX, card: Card { when, and, kind, on } });
    }
    must(w, Command::Rule { n: u8::MAX, rule: Some(Rule { good: Good::Cloth, above: true, level: surplus, kind: Weaver, on: false }) });
    must(w, Command::Rule { n: u8::MAX, rule: Some(Rule { good: Good::Briquette, above: false, level: 50, kind: BusYard, on: false }) });
    // One old stack is read already, the others wait to be sorted.
    must(w, Command::Recall { stack: 0, order: [0, 1, 2, 3, 4] });
    // The archive's reader stops the salvage towers once their core store is full.
    w.visit(w.isle_at(Site::Archive).unwrap());
    let limit = (w.room() * 4 / 5) as u16;
    let card = Card { when: good(Good::Core, true, limit), and: None, kind: Salvage, on: false };
    must(w, Command::Punch { deck: 0, n: u8::MAX, card });
    w.visit(0);
}

/// Traders keep every isle going: they take what is too much and bring what
/// runs out.
fn trade(w: &mut World) {
    use Good::*;
    for k in 0..w.isles.len() as u8 {
        w.visit(k);
        if w.site == Site::Orbit {
            continue;
        }
        let room = w.room();
        let recipes: Vec<_> = w.all().filter_map(|(n, _)| w.recipe(n)).collect();
        for good in ALL {
            // Iridium and crystals come from space. Spoil belongs to earthworks.
            if matches!(good, Iridium | Crystal | Spoil) {
                continue;
            }
            let makes = recipes.iter().any(|r| r.gives.iter().any(|t| t.0 == good));
            let uses = recipes.iter().any(|r| r.takes.iter().any(|t| t.0 == good));
            let staple = matches!(good, Water | Food | Briquette | Algae | Tool);
            let household = libanysky::rules::people::NEEDS.iter().any(|t| t.0 == good);
            let order = if makes && !staple && !household {
                Order { deal: Deal::Sell, level: (room * 3 / 4) as u16 }
            } else if uses || staple || household {
                Order { deal: Deal::Buy, level: (room * 3 / 5) as u16 }
            } else {
                continue;
            };
            w.run(Command::Trade { good, order }).expect("tradable good");
        }
    }
    w.visit(0);
}

pub fn world() -> World {
    let mut w = World::plain(7);
    w.known = (1 << TOPICS.len()) - 1;
    // Weight is looked at when everything stands and the lifters are warm.
    w.anywhere = true;
    w.soundings = 7;
    home(&mut w);
    pass(&mut w, 60);
    for site in [Site::Spring, Site::Glass, Site::Storm, Site::Growth, Site::Archive, Site::Launch, Site::Wreck] {
        must(&mut w, Command::Found(site));
    }
    pass(&mut w, 320);
    for site in [Site::Spring, Site::Glass, Site::Storm, Site::Growth, Site::Archive, Site::Launch, Site::Wreck] {
        colony(&mut w, site);
    }
    pass(&mut w, 60);
    let launch = w.isle_at(Site::Launch).unwrap();
    w.visit(launch);
    must(&mut w, Command::Launch(Mission::Station));
    pass(&mut w, 310);
    orbit(&mut w);
    features::prepare(&mut w);
    ships(&mut w);
    orders(&mut w);
    trade(&mut w);
    // Long enough for rollers, ships, trains and traders to have been around.
    pass(&mut w, 1500);
    for k in 0..w.isles.len() as u8 {
        w.visit(k);
        if w.site == Site::Orbit {
            continue;
        }
        let extra: &[Kind] = match w.site {
            Site::Storm => &[Wind, Wind, Battery, BrassLamp],
            Site::Glass | Site::Launch => &[Solar, Solar, Battery, BrassLamp],
            Site::Spring | Site::Growth => &[SteamFountain, BrassLamp, Solar],
            Site::Archive => &[ClockColumn, Battery, Solar],
            Site::Wreck => &[Wind, SteamTank, BrassLamp],
            _ => &[Solar, Wind, BrassLamp, SteamFountain, ClockColumn],
        };
        Plan { split: if w.site == Site::Home { 24 } else { 27 } }.fill(&mut w, extra);
        hills::raise(&mut w);
    }
    w.visit(0);
    pass(&mut w, 120);
    last_touch(&mut w);
    w
}

/// A bright and calm hour with something to decide in every window.
fn last_touch(w: &mut World) {
    // Two topics are left for the labs.
    w.known &= !(1 << Topic::Shield as u32 | 1 << Topic::LongShift as u32);
    for (task, mode) in [Mode::Off, Mode::Ask, Mode::Ask, Mode::Ask, Mode::Ask, Mode::Ask].into_iter().enumerate() {
        must(w, Command::Allow { task: task as u8, mode });
    }
    w.lotse.wishes.clear();
    while w.choices().is_empty() {
        w.sparks += 100;
    }
    let launch = w.isle_at(Site::Launch).unwrap();
    w.visit(launch);
    must(w, Command::Launch(Mission::Asteroid));
    // A building hangs below the crane ship and can be set down here.
    w.visit(0);
    if w.crane_here(false).is_none() {
        let ship = (0..w.ships.len() as u16).find(|n| w.ship(*n).is_some_and(|s| s.class == Class::Crane)).unwrap();
        must(w, Command::Send { ship });
        pass(w, 120);
    }
    // Morning, and no storm anywhere for a while.
    let calm = |w: &mut World| (0..w.isles.len() as u8).all(|k| {
        w.visit(k);
        let calm = w.storm == 0 && w.next_storm().is_none_or(|s| s.0 > w.now + 120_000);
        w.visit(0);
        calm
    });
    while !(20_000..60_000).contains(&(w.now % DAY)) || !calm(w) {
        pass(w, 10);
    }
    let spring = w.isle_at(Site::Spring).unwrap();
    w.visit(spring);
    let house = first(w, House);
    (w.plea, w.feast) = (None, Some(Feast { house, until: w.now + FEAST }));
    w.visit(0);
    let house = w.all().find(|(_, b)| b.kind == House && b.level == 2).unwrap().0;
    (w.plea, w.feast) = (Some(Plea { house, what: 2, until: w.now + 600_000 }), None);
    for k in 0..w.isles.len() as u8 {
        w.visit(k);
        // The roller has something left to do.
        w.fields.iter_mut().skip((40 * SIDE) as usize).for_each(|f| f.paved = false);
        let room = w.room();
        for good in ALL {
            w.stock[good as usize] = room * 11 / 20;
        }
        (w.stock[Good::Iridium as usize], w.stock[Good::Crystal as usize]) = (60, if w.site == Site::Orbit { 30 } else { 0 });
        w.made[Good::Crystal as usize] = w.made[Good::Crystal as usize].max(1);
        if w.count(Paver) > 0 {
            let building = first(w, Paver);
            (0..2).for_each(|_| w.run(Command::Switch { building }).unwrap());
        }
    }
    w.visit(0);
    let building = (0..w.buildings.len() as u16).find(|n| w.can_upgrade(*n).is_ok()).expect("nobody wants a better house");
    w.run(Command::Upgrade { building }).unwrap();
    features::finish(w);
    w.crowns = 1_000_000;
    w.anywhere = false;
    w.notes.clear();
}

/// What is not as it should be, for whoever changes the game above.
pub fn about(w: &mut World) {
    let here = w.here;
    for k in 0..w.isles.len() as u8 {
        w.visit(k);
        let (tons, most) = w.weight();
        let (gives, asks) = w.thinking();
        println!("== {:?}: {} buildings, {tons}/{most} t, hands {:?}, people {:?}, thinking {gives}/{asks}, storm {}", w.site, w.all().count(), w.hands, (1..=4).map(|l| w.people(l)).collect::<Vec<_>>(), w.storm);
        for net in &w.nets {
            println!("   {} {}/{} kW, {} members, {} fields", if net.power { "current" } else { "steam" }, net.supply, net.demand, net.members.len(), net.lines);
        }
        println!("   moods {:?}, stock {:?}", w.moods(), w.stock);
        let mut list: Vec<String> = w.all().filter_map(|(n, b)| libanysky::rules::goals::trouble(w, n).map(|(text, good)| format!("{:?}: {text} {}", b.kind, good.map_or("", |g| g.name())))).collect();
        list.sort();
        let all = list.clone();
        list.dedup();
        for line in list {
            println!("   {} x {line}", all.iter().filter(|l| **l == line).count());
        }
        for y in 4..60 {
            let line: String = (4..60).map(|x| {
                let f = w.field(x, y);
                let b = f.building.checked_sub(1).and_then(|n| w.building(n));
                match (b, f.top, f.ground) {
                    (Some(b), ..) => format!("{:?}", b.kind).chars().next().unwrap(),
                    (_, _, Ground::Sky) => ' ',
                    (_, Top::Free, Ground::Water) => '~',
                    (_, Top::Free, _) => '.',
                    (_, t, _) if t.rail() => '#',
                    (_, t, _) if t.road() => '=',
                    _ => '>',
                }
            }).collect();
            println!("{y:3} {}", line.trim_end());
        }
    }
    w.visit(here);
}
