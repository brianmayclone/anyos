//! What the construction yards have made: new land in a bay of every rocky
//! isle, each part at another height, with a road and something on top. The
//! last order of each isle is still being worked on when the player arrives.

use super::{facing, features, fits, lot, must, pass, rich, street, Building, Command, Kind, Lie, Site, World, BASE, SIDE};
use libanysky::rules::earth::Shaping;
use libanysky::rules::island::Ground;
use libanysky::rules::links::Span;
use Kind::*;

/// How far the yard of this isle is built up, and so how high it gets.
pub(super) fn yard(site: Site) -> u8 {
    match site {
        Site::Wreck => 4,
        Site::Home | Site::Storm => 3,
        Site::Spring | Site::Growth | Site::Launch => 2,
        _ => 1,
    }
}

/// Open sky at a corner of an isle, with its shore in the west. Rows count
/// from the one next to the town, towards the rim.
pub(super) struct Bay {
    west: i32,
    row: i32,
    step: i32,
    /// The rows of its roads, up the hill and down into the hollow.
    road: i32,
    lane: i32,
}
/// The last field that may become land.
const EAST: i32 = SIDE - 5;
/// Rows of the hill beside the road and of the hollow.
const HILL: [i32; 2] = [0, 5];
const HOLLOW: [i32; 2] = [9, 15];
/// Columns of the high hill behind the first one, and of its road.
const TOWER: [i32; 2] = [53, EAST];
const PATH: i32 = 57;

impl Bay {
    pub(super) fn of(site: Site) -> Option<Bay> {
        match site {
            Site::Orbit => None,
            Site::Home => Some(Bay { west: 46, row: 18, step: -1, road: 2, lane: 10 }),
            _ => Some(Bay { west: 45, row: 41, step: 1, road: 3, lane: 11 }),
        }
    }
    fn y(&self, row: i32) -> i32 {
        self.row + self.step * row
    }
    pub(super) fn covers(&self, x: i32, y: i32) -> bool {
        // The row before the hill stays open, or it could not rise beside the town.
        x >= self.west && (y - self.row) * self.step >= -1
    }
    /// Rows of the bay up to the rim of the map.
    fn rows(&self) -> i32 {
        if self.step > 0 { EAST - self.row } else { self.row - 4 }
    }
    fn part(&self, [x0, x1]: [i32; 2], [r0, r1]: [i32; 2]) -> [[i32; 2]; 2] {
        [[x0, self.y(r0)], [x1, self.y(r1.min(self.rows()))]]
    }
    fn hill(&self) -> [[i32; 2]; 2] {
        self.part([self.west, EAST], HILL)
    }
    fn hollow(&self) -> [[i32; 2]; 2] {
        self.part([self.west, self.west + 6], HOLLOW)
    }
    fn tower(&self) -> [[i32; 2]; 2] {
        self.part(TOWER, [HILL[1] + 1, i32::MAX])
    }
}

/// New land whose level part is so many steps above the valley.
fn reclaim(w: &mut World, [from, to]: [[i32; 2]; 2], goal: i32) {
    rich(w);
    // Asked for without a rise, it tells the height of the shore.
    let shore = w.reclaiming(from, to, 0).unwrap_or_else(|e| panic!("{:?}: no land at {from:?}: {e:?}", w.site)).fill.shore;
    must(w, Command::Reclaim { from, to, rise: (i32::from(BASE) + goal - i32::from(shore)) as i8 });
}

/// Until all excavators have done what was ordered.
fn finish(w: &mut World) {
    for _ in 0..30 {
        let busy = (0..w.isles.len() as u8).any(|k| { w.visit(k); !w.digs.is_empty() });
        w.visit(0);
        if !busy {
            return;
        }
        pass(w, 30);
    }
    rocky(w, |w, _| for d in &w.digs {
        println!("{:?}: {} steps left of {}, trouble {:?}", w.site, w.steps_left(d), d.whole, libanysky::rules::goals::trouble(w, super::first(w, Digger)).map(|t| t.0));
    });
    panic!("the excavators never finish");
}

/// So many steps the hill of this isle is high.
fn height(site: Site) -> i32 {
    [2, 4, 8, 8][usize::from(yard(site)) - 1]
}

fn rocky(w: &mut World, mut f: impl FnMut(&mut World, Bay)) {
    for k in 0..w.isles.len() as u8 {
        w.visit(k);
        if let Some(bay) = Bay::of(w.site) {
            f(w, bay);
        }
    }
    w.visit(0);
}

/// Something in this part of the new land, its door at the road.
fn place(w: &mut World, [from, to]: [[i32; 2]; 2], kinds: &[Kind]) {
    for &kind in kinds {
        let spot = (from[1].min(to[1])..=from[1].max(to[1])).flat_map(|y| (from[0]..=to[0]).rev().map(move |x| [x, y])).find_map(|[x, y]| {
            let mut b = Building::new(kind, x, y, 0);
            b.turn = facing(w, &b)?;
            (b.fields().all(|[x, y]| w.field(x, y).made && w.lie(x, y) == Lie::Flat) && fits(w, &b)).then_some(b)
        });
        match spot {
            Some(b) => must(w, Command::Build { kind, x: b.x, y: b.y, turn: b.turn }),
            None => println!("{:?}: no room for {kind:?} on the new land", w.site),
        }
    }
}

/// Every yard gets its machine and fills the hill first.
pub(super) fn hills(w: &mut World) {
    rocky(w, |w, bay| {
        for building in features::buildings(w, Digger) {
            (1..yard(w.site)).for_each(|_| must(w, Command::UpgradeDigger(building)));
        }
        // With thousands of loads ahead, carts could not keep the shed filled.
        for building in features::buildings(w, TipperShed) {
            must(w, Command::Switch { building });
        }
        reclaim(w, bay.hill(), height(w.site));
    });
}

/// What lies behind the hill, while ships and drones are fitted out.
pub(super) fn hollows(w: &mut World) {
    finish(w);
    rocky(w, |w, bay| {
        // Four steps below the shore, if the machine gets down there.
        let shore = i32::from(w.level(bay.west, bay.y(bay.lane))) - i32::from(BASE);
        let depth = (shore - 4).max(-[2, 4, 4, 4][usize::from(yard(w.site)) - 1]);
        if w.site == Site::Wreck {
            // As high as anything can be.
            reclaim(w, bay.tower(), 16);
        } else {
            reclaim(w, bay.hollow(), depth);
        }
    });
}

/// Roads and buildings on all the land that is ready by now.
pub(super) fn settle(w: &mut World) {
    finish(w);
    rocky(w, |w, bay| {
        let y = bay.y(bay.road);
        street(w, [bay.west, y], [EAST, y]);
        if w.site == Site::Wreck {
            street(w, [bay.west, y + 1], [EAST, y + 1]);
            street(w, [PATH, y], [PATH, EAST]);
            place(w, bay.tower(), &[Wind, Wind, SteamFountain, ClockColumn]);
        } else {
            let y = bay.y(bay.lane);
            street(w, [bay.west, y], [bay.west + 6, y]);
            place(w, bay.hollow(), if w.site == Site::Home { &[Condenser] } else { &[Condenser, Tank] });
        }
        let works: &[Kind] = match w.site {
            Site::Home => &[Depot, Tavern, House, Wind, BrassLamp],
            Site::Glass | Site::Launch => &[Solar, Solar, Battery, BrassLamp],
            Site::Archive => &[Solar, Wind, ClockColumn],
            _ => &[Wind, House, Tavern, BrassLamp],
        };
        place(w, bay.hill(), works);
    });
}

/// A platform on posts above a slope, and one over the open sky.
pub(super) fn platform(w: &mut World) {
    for posts in [true, false] {
        let spot = (4..SIDE - 8).step_by(4).flat_map(|y| (4..SIDE - 8).step_by(4).map(move |x| [x, y])).filter(|&[x, y]| {
            let fields = || (0..16).map(|i| [x + i % 4, y + i / 4]);
            let sky = fields().filter(|[x, y]| w.field(*x, *y).ground == Ground::Sky).count();
            let free = fields().all(|[x, y]| !lot(w.site, x, y) && !Bay::of(w.site).is_some_and(|b| b.covers(x, y)) && w.field(x, y).building == 0);
            free && (if posts { sky == 0 } else { sky > 8 }) && w.can_lay_platform(x, y).is_ok()
        }).min_by_key(|[x, y]| (x - SIDE / 2).abs() + (y - SIDE / 2).abs());
        match spot {
            Some([x, y]) => must(w, Command::Platform { x, y }),
            None => println!("{:?}: no platform, posts {posts}", w.site),
        }
    }
}

/// Orders that are under way at the start. Nobody waits for them.
pub(super) fn begin(w: &mut World) {
    rocky(w, |w, bay| match w.site {
        Site::Wreck => {
            for building in features::buildings(w, TipperShed) {
                must(w, Command::Switch { building });
                let shed = w.buildings[usize::from(building)].as_mut().unwrap();
                TipperShed.spec().recipe.as_ref().unwrap().takes.iter().enumerate().for_each(|(i, t)| shed.has[i] = t.1 * 4);
            }
            reclaim(w, bay.hollow(), -4);
        }
        // The rest of this bay is for the player.
        Site::Home | Site::Storm | Site::Archive => {
            let goal = height(w.site) / 2;
            reclaim(w, bay.part(TOWER, [HILL[1] + 1, HILL[1] + 8]), goal);
        }
        Site::Glass | Site::Growth | Site::Launch => level(w),
        Site::Spring => canal(w),
        Site::Orbit => {}
    });
    let storm = w.isle_at(Site::Storm).unwrap();
    w.visit(storm);
    tunnel(w);
    w.visit(0);
}

/// A slope at the rim becomes a building plot.
fn level(w: &mut World) {
    let spot = (4..SIDE - 10).flat_map(|y| (4..SIDE - 10).map(move |x| [x, y])).filter_map(|from| {
        let to = [from[0] + 5, from[1] + 4];
        let plan = w.survey(Shaping::Level, from, to).ok()?;
        (plan.blocked.is_empty() && !plan.rock && plan.dug > 0 && plan.filled > 0).then_some((plan.dug + plan.filled, from, to))
    }).max_by_key(|s| s.0);
    match spot {
        Some((_, from, to)) => must(w, Command::Shape { how: Shaping::Level, from, to }),
        None => println!("{:?}: nothing to level", w.site),
    }
}

/// A second way for the lake in the north, to the eastern rim.
fn canal(w: &mut World) {
    let source = (0..w.fields.len()).map(libanysky::rules::island::place).filter(|&[x, y]| y < super::STEP && w.field(x, y).ground == Ground::Water).max_by_key(|p| (p[0], -p[1])).expect("no lake");
    let to = (M_EAST..SIDE - 4).rev().flat_map(|x| (4..20).map(move |y| [x, y])).find(|to| w.bed(source, *to).is_ok());
    match to {
        Some(to) => must(w, Command::Canal { from: source, to }),
        None => println!("{:?}: no bed for a canal", w.site),
    }
}
const M_EAST: i32 = 42;

/// The rock mill drills through a hill.
fn tunnel(w: &mut World) {
    let spot = (4..SIDE - 4).flat_map(|y| (4..SIDE - 4).map(move |x| [x, y])).flat_map(|from| (4..20).flat_map(move |n| [[from, [from[0] + n, from[1]]], [from, [from[0], from[1] + n]]]))
        .filter(|[_, to]| to[0] < SIDE - 4 && to[1] < SIDE - 4)
        .find(|[from, to]| w.can_span(Span::Tunnel, *from, *to).is_ok());
    match spot {
        Some([from, to]) => must(w, Command::Span { span: Span::Tunnel, from, to }),
        None => println!("{:?}: no hill for a tunnel", w.site),
    }
}
