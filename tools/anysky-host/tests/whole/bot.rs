//! Somebody who plays from the first condenser to the farship. It knows
//! nothing but the rules: it builds what the next step needs, and more of
//! whatever is short.

use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::{inside, Ground, SIDE};
use libanysky::rules::kinds::{self, Kind};
use libanysky::rules::mood::comforts;
use libanysky::rules::people::beds;
use libanysky::rules::research::Topic;
use libanysky::rules::ships::Class;
use libanysky::rules::sites::Site;
use libanysky::rules::space::Mission;
use libanysky::rules::trade::{Deal, Order};
use libanysky::rules::world::Building;
use libanysky::rules::{goals, Command, Refused, World};

const M: i32 = SIDE / 2;
/// Roads run along these rows, with pipes and cables above them.
const ROWS: [i32; 9] = [M + 2, M - 4, M + 8, M - 10, M + 14, M - 16, M + 20, M - 22, M + 26];
/// And these join them.
const JOINS: [i32; 2] = [M - 6, M + 6];

#[derive(Clone, Copy, Debug)]
pub enum Step {
    /// So many of these on this isle.
    Have(Site, Kind, usize),
    Study(Topic),
    Settle(Site),
    /// A ship from here to there with these goods, and others back.
    Line(Class, Site, Site, &'static [Good], &'static [Good]),
    /// So many people of this level.
    People(u8, u32),
    Fly(Mission, u32),
    /// This much in the depot there.
    Stock(Site, Good, i32),
}

pub struct Bot {
    pub w: World,
    steps: Vec<Step>,
    pub at: usize,
    /// When each goal of the game was reached, in seconds.
    pub reached: Vec<(usize, u64)>,
    pub log: Vec<String>,
    waits: String,
    /// The next depot belongs here.
    near: Option<[i32; 2]>,
    /// When something was last built on each isle.
    built: [u64; 9],
    /// Who has been looked at in this round.
    seen: Vec<u16>,
    /// More fire is being made for the lifters.
    rescue: bool,
}

fn producer(good: Good) -> Option<Kind> {
    kinds::ALL.into_iter().filter(|k| !matches!(k, Kind::Pump | Kind::Salvage | Kind::Greenhouse | Kind::CrystalOven)).find(|k| k.spec().recipe.as_ref().is_some_and(|r| r.gives.iter().any(|t| t.0 == good)))
}

/// The level of a house once its scaffold is gone.
fn soon(b: &Building) -> u8 {
    b.level + u8::from(b.raise.is_some())
}

impl Bot {
    pub fn new(seed: u32, steps: Vec<Step>) -> Bot {
        Bot { w: World::new(seed), steps, at: 0, reached: Vec::new(), log: Vec::new(), waits: String::new(), near: None, built: [0; 9], seen: Vec::new(), rescue: false }
    }

    fn enter(&mut self, site: Site) -> bool {
        self.w.isle_at(site).map(|k| self.w.visit(k)).is_some()
    }

    /// Road, pipe and cable here. False if there is no ground or no money.
    fn way(&mut self, x: i32, y: i32) -> bool {
        let f = self.w.field(x, y);
        if f.building > 0 {
            return false;
        }
        if f.ground == Ground::Sky && !self.platform(x, y) {
            return false;
        }
        if !self.w.field(x, y).top.road() && self.w.run(Command::Road { x, y }).is_err() {
            return false;
        }
        let _ = self.w.run(Command::Pipe { x, y });
        let _ = self.w.run(Command::Cable { x, y });
        true
    }
    fn platform(&mut self, x: i32, y: i32) -> bool {
        match self.w.run(Command::Platform { x, y }) {
            Err(Refused::Missing(good)) => {
                self.waits = format!("{} platform lacks {good:?}", self.waits);
                self.buy(good, 60);
                false
            }
            r => r.is_ok(),
        }
    }
    /// How far this row is a road without a gap from one of the joins.
    fn open(&self, x: i32, row: i32) -> bool {
        self.w.field(x, row).top.road()
    }

    /// The row grows until it passes this place.
    fn reach(&mut self, row: i32, x0: i32, x1: i32) -> bool {
        // From the join on the same side, and up or down to the first row.
        let join = JOINS.into_iter().min_by_key(|j| (j - x0).abs()).unwrap();
        let (a, b) = (row.min(ROWS[0]), row.max(ROWS[0]));
        for x in join.min(M)..=join.max(M) {
            if !self.open(x, ROWS[0]) && !self.way(x, ROWS[0]) {
                return false;
            }
        }
        let mut list: Vec<i32> = (a..=b).collect();
        if row < ROWS[0] {
            list.reverse();
        }
        for y in list {
            if !self.open(join, y) && !self.way(join, y) {
                return false;
            }
        }
        let (from, to) = (join.min(x0), join.max(x1));
        let mut list: Vec<i32> = (from..=to).collect();
        list.sort_by_key(|x| (x - join).abs());
        for x in list {
            if !self.open(x, row) && !self.way(x, row) {
                return false;
            }
        }
        // Lines may be missing from times when nobody knew cables.
        for x in from..=to {
            self.way(x, row);
        }
        for y in a..=b {
            self.way(join, y);
        }
        true
    }

    /// A place at a road, if there is one with solid ground below.
    fn place(&self, kind: Kind) -> Option<(i32, i32, i32)> {
        let [bw, bh] = kind.spec().size;
        let mut best: Option<(i32, (i32, i32, i32))> = None;
        for (r, row) in ROWS.into_iter().enumerate() {
            for x in M - 28..M + 27 {
                if JOINS.iter().any(|j| (x..x + bw).contains(j)) {
                    continue;
                }
                for y in [row - bh, row + 1] {
                    // A place to go to is of no use far away.
                    if kind.leisure() && self.near.is_some_and(|[a, b]| (x - a).abs().max((y - b).abs()) > 7) {
                        continue;
                    }
                    if self.w.can_build(kind, x, y, 0).is_ok() {
                        // Nobody likes to live beside a steam hammer.
                        let near = |b: &Building| {
                            let [w, h] = b.size();
                            (b.x - x - bw).max(x - b.x - w) < 4 && (b.y - y - bh).max(y - b.y - h) < 4
                        };
                        let bad = match kind {
                            Kind::House => self.w.all().filter(|(_, b)| b.kind.loud() && near(b)).count(),
                            k if k.loud() => self.w.all().filter(|(_, b)| b.kind == Kind::House && near(b)).count(),
                            _ => 0,
                        };
                        let score = 40 * bad.min(5) as i32 + match self.near {
                            Some([a, b]) => (x - a).abs() + (y - b).abs(),
                            None => r as i32 * 7 + (x + bw / 2 - M).abs(),
                        };
                        if best.is_none_or(|b| score < b.0) {
                            best = Some((score, (x, y, row)));
                        }
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    /// More ground at the nearest free place along a row.
    fn grow(&mut self) -> bool {
        let mut best: Option<(i32, i32, i32)> = None;
        for (r, row) in ROWS.into_iter().enumerate() {
            for x in M - 26..M + 26 {
                for y in [row - 2, row + 2] {
                    if inside(x, y) && self.w.field(x, y).ground == Ground::Sky && self.w.can_lay_platform(x, y).is_ok() {
                        let score = match self.near {
                            Some([a, b]) => (x - a).abs() + (y - b).abs(),
                            None => r as i32 * 7 + (x - M).abs(),
                        };
                        if best.is_none_or(|b| score < b.0) {
                            best = Some((score, x, y));
                        }
                    }
                }
            }
        }
        if best.is_none() { self.waits.push_str(" and no place for a platform"); }
        best.is_some_and(|(_, x, y)| self.platform(x, y))
    }

    /// The isle is full: a depot goes, where there are plenty of them.
    fn make_room(&mut self, kind: Kind) -> bool {
        if kind == Kind::Depot || self.w.count(Kind::Depot) * 12 < self.w.all().count() {
            return false;
        }
        let goal = self.near.unwrap_or([M, M]);
        let Some((x, y)) = self.w.all().filter(|(_, b)| b.kind == Kind::Depot).min_by_key(|(_, b)| (b.x - goal[0]).abs() + (b.y - goal[1]).abs()).map(|(_, b)| (b.x, b.y)) else { return false };
        self.w.run(Command::Clear { x, y }).is_ok()
    }

    fn buy(&mut self, good: Good, n: i32) {
        // Not more than half of what is there.
        let most = (self.w.crowns / 2 / (2 * good.price())) as i32 + self.w.stock[good as usize];
        let level = n.min(most).max(0) as u16;
        self.w.orders[good as usize] = Order { deal: Deal::Buy, level };
    }

    /// Try to build one of these on the isle one is at.
    fn build(&mut self, kind: Kind) -> bool {
        let s = kind.spec();
        if kind == Kind::Depot && self.w.count(kind) * 10 > self.w.all().count() + 8 {
            return false;
        }
        if s.needs.is_some_and(|t| !self.w.knows(t)) {
            self.waits = format!("{kind:?} is unknown");
            return false;
        }
        for (good, n) in s.goods {
            if self.w.stock[*good as usize] < i32::from(*n) + 4 {
                self.waits = format!("{kind:?} needs {good:?} at {:?}", self.w.site);
                self.buy(*good, i32::from(*n) * 2 + 40);
                // It is needed again and again, so make more of it.
                if self.w.site == Site::Home && !self.rescue && self.w.crowns > 1500 && !self.waits_long() {
                    self.rescue = true;
                    self.seen.clear();
                    let done = producer(*good) != Some(kind) && self.more(*good, 1);
                    self.rescue = false;
                    return done;
                }
                return false;
            }
        }
        if self.w.crowns < s.crowns + 80 {
            self.waits = format!("{kind:?} needs crowns");
            return false;
        }
        let (tons, most) = (self.w.weight().0, self.w.may_carry(kind));
        // The reserve is there for the kettle that warms the lifters again.
        let spare = if self.w.knows(Topic::Lift) { 40 } else { 0 };
        if tons + self.w.burden(kind) + spare > most && self.w.burden(kind) > 0 {
            let help = if self.w.site == Site::Orbit { Kind::Radiator } else { Kind::Lifter };
            self.waits = format!("{kind:?} is too heavy");
            // More kettles are of no use without more fire.
            let cold = self.w.all().find(|(_, b)| b.kind == Kind::Lifter && b.rate < 900).map(|b| b.0);
            if let Some(n) = cold {
                if kind == Kind::Boiler {
                    return self.throttle();
                }
                if self.rescue {
                    return false;
                }
                self.rescue = true;
                self.seen.clear();
                let done = self.mend(n, 1);
                self.rescue = false;
                return done;
            }
            return kind != help && self.build(help);
        }
        let Some((x, y, row)) = self.place(kind) else {
            self.waits = format!("no room for {kind:?} at {:?}", self.w.site);
            return self.grow() || self.make_room(kind);
        };
        if !self.reach(row, x, x + s.size[0] - 1) {
            self.waits = format!("no way to {kind:?}");
            return false;
        }
        match self.w.run(Command::Build { kind, x, y, turn: 0 }) {
            Ok(()) => {
                let t = self.w.now / 1000;
                self.built[self.w.here as usize] = self.w.now;
                self.log.push(format!("{:>6} {:?}: {kind:?}", t, self.w.site));
                true
            }
            Err(e) => {
                self.waits = format!("{kind:?}: {e:?}");
                false
            }
        }
    }

    /// No kettle can be added while the lifters are cold. After five minutes
    /// without a way out a turbine stops, so that they get its steam.
    fn throttle(&mut self) -> bool {
        if self.w.now < self.built[self.w.here as usize] + 300_000 {
            return false;
        }
        let hungry = self.w.all().find(|(_, b)| b.kind == Kind::Turbine && b.on).map(|b| b.0);
        hungry.is_some_and(|building| self.w.run(Command::Switch { building }).is_ok())
    }
    /// It runs again as soon as there is steam to spare.
    fn unthrottle(&mut self) -> bool {
        let waits = self.w.all().find(|(n, b)| {
            b.kind == Kind::Turbine && !b.on && self.w.net_of(*n, false).is_some_and(|t| t.supply - t.demand >= 120)
        });
        waits.map(|b| b.0).is_some_and(|building| self.w.run(Command::Switch { building }).is_ok())
    }

    /// Whatever is short on this isle. True if something was done.
    fn care(&mut self) -> bool {
        let home = self.w.site == Site::Home;
        let orbit = self.w.site == Site::Orbit;
        // Sell what is plenty, but only what nobody waits for.
        if !orbit {
            for good in goods::ALL {
                let g = good as usize;
                let keep = 140.min(self.w.room() * 2 / 3);
                if self.w.stock[g] > keep {
                    self.w.orders[g] = Order { deal: Deal::Sell, level: (keep - 10) as u16 };
                } else if self.w.orders[g].deal == Deal::Buy && self.w.stock[g] >= i32::from(self.w.orders[g].level) {
                    self.w.orders[g] = Order::default();
                }
            }
        }
        // Keep the launch port supplied for orbital ferries and the final flight.
        if self.w.site == Site::Launch && self.w.isle_at(Site::Orbit).is_some()
            && self.w.crowns > 12000 && self.w.stock[Good::Fuel as usize] < 60 {
            self.buy(Good::Fuel, 130);
        }
        if orbit {
            return false;
        }
        if self.waits_long() {
            return false;
        }
        if home && self.w.knows(Topic::Mechanics) && self.w.crowns > 1600
            && self.w.count(Kind::RepairShop) * 65 < self.w.all().count()
            && self.build(Kind::RepairShop) {
            return true;
        }
        if self.unthrottle() {
            return true;
        }
        // Before anybody knows how to carry more, keep a place for the lab.
        let (tons, most) = self.w.weight();
        if home && !self.w.knows(Topic::Lift) && tons + 100 > most {
            return false;
        }
        // Hands before machines, and fire before all that burns.
        for crew in (0..4u8).rev() {
            if self.w.jobs(crew) > 0 && self.w.hands[usize::from(crew)] < 950 && self.hire(crew) {
                return true;
            }
        }
        // Those who know the most are asked what they miss.
        if home && self.w.crowns > 2000 && self.w.people(3) > 0 && self.cheer(3) {
            return true;
        }
        let mut list: Vec<(u16, Kind)> = self.w.all().map(|(n, b)| (n, b.kind)).collect();
        list.sort_by_key(|(_, k)| match k {
            Kind::Boiler => 0,
            Kind::Lifter => 1,
            Kind::Turbine => 2,
            Kind::House => 4,
            _ => 3,
        });
        self.seen.clear();
        for (n, _) in list {
            if self.mend(n, 0) {
                return true;
            }
        }
        false
    }

    /// Something new needs half a minute until its carts have come around.
    fn waits_long(&self) -> bool {
        self.w.now < self.built[self.w.here as usize] + 30_000
    }

    fn hire(&mut self, crew: u8) -> bool {
        let level = crew + 1;
        let places: u32 = self.w.all().filter(|(_, b)| b.kind == Kind::House && soon(b) == level).map(|_| u32::from(beds(level))).sum();
        if self.w.jobs(crew) <= places {
            return false;
        }
        if crew == 0 { self.build(Kind::House) } else { self.lift(crew) }
    }

    /// Look at what the game says about this building and do what helps.
    fn mend(&mut self, n: u16, deep: u8) -> bool {
        let Some((text, good)) = goals::trouble(&self.w, n) else { return false };
        if deep > 6 || self.seen.contains(&n) {
            return false;
        }
        self.seen.push(n);
        if let Some(good) = good {
            return !text.starts_with("Lager voll") && self.more(good, deep + 1);
        }
        if text.starts_with("Abholung") {
            let b = self.w.building(n).unwrap();
            self.near = Some([b.x, b.y]);
            let done = self.build(Kind::Depot);
            self.near = None;
            return done;
        }
        if text.starts_with("Zu wenig Arb") {
            return self.hire(0);
        }
        let (makers, more) = match text {
            "Zu wenig Dampf" => ([Kind::Boiler, Kind::Boiler], Kind::Boiler),
            "Zu wenig Strom" => ([Kind::Turbine, Kind::Wind], if self.w.knows(Topic::Turbines) { Kind::Turbine } else { Kind::Wind }),
            _ => return false,
        };
        self.stronger(&makers, more, deep)
    }
    /// The makers get what they lack, or there will be one more.
    fn stronger(&mut self, makers: &[Kind], more: Kind, deep: u8) -> bool {
        let list: Vec<u16> = self.w.all().filter(|(_, b)| makers.contains(&b.kind)).map(|b| b.0).collect();
        let bad: Vec<u16> = list.iter().copied().filter(|n| goals::trouble(&self.w, *n).is_some_and(|t| t.0 != "Niemand braucht Dampf" && !t.0.starts_with("Lager voll"))).collect();
        if bad.len() * 3 > list.len() {
            return bad.into_iter().any(|n| self.mend(n, deep + 1));
        }
        self.build(more)
    }
    fn more(&mut self, good: Good, deep: u8) -> bool {
        let kept = libanysky::rules::people::NEEDS.iter().position(|t| t.0 == good).map_or(0, |i| self.w.kept[i]);
        if self.w.stock[good as usize] > kept + 40 {
            // There is enough of it, only nobody brings it.
            return self.build(Kind::Depot);
        }
        let Some(kind) = producer(good).filter(|k| k.spec().needs.is_none_or(|t| self.w.knows(t)) && k.spec().only.is_none_or(|s| s == self.w.site)) else {
            return false;
        };
        if self.w.crowns > 3000 && good.price() < 60 {
            self.buy(good, 100 + kept);
        }
        if self.w.site != Site::Home && good.price() > 8 {
            return false;
        }
        if kind == Kind::Acre && self.w.count(Kind::TractorYard) * 6 <= self.w.count(Kind::Acre) {
            return self.build(Kind::TractorYard);
        }
        if kind == Kind::Acre && self.place(kind).is_none() {
            self.buy(good, 80);
            return false;
        }
        self.stronger(&[kind], kind, deep)
    }

    /// The best house of this level gets the places its people miss.
    fn cheer(&mut self, level: u8) -> bool {
        let best = self.w.all().filter(|(n, b)| b.kind == Kind::House && b.level == level && self.w.noise(*n).is_none()).max_by_key(|(_, b)| (b.people, b.mood)).map(|b| b.0);
        let Some(n) = best else { return false };
        for c in comforts(level) {
            let Some(kind) = c.place.filter(|k| k.spec().needs.is_none_or(|t| self.w.knows(t))) else { continue };
            if let Some(p) = self.w.place_for(n, kind) {
                if !self.w.opened(p) && self.mend(p, 1) {
                    return true;
                }
                continue;
            }
            let b = self.w.building(n).unwrap();
            if self.w.count(kind) >= 4 {
                continue;
            }
            // Close enough to be used, and not so close that it is heard.
            self.near = Some([b.x, b.y]);
            let done = self.build(kind);
            self.near = None;
            return done;
        }
        false
    }

    /// One house of this level becomes better.
    fn lift(&mut self, level: u8) -> bool {
        let ready = self.w.all().find(|(n, b)| b.kind == Kind::House && b.level == level && self.w.can_upgrade(*n).is_ok()).map(|b| b.0);
        let Some(building) = ready else {
            self.waits = format!("no house of level {level} is ready");
            if self.cheer(level) {
                return true;
            }
            // Somebody has to learn before that.
            let some = self.w.all().any(|(_, b)| b.kind == Kind::House && (b.level == level || soon(b) == level));
            return !some && if level > 1 { self.lift(level - 1) } else { self.build(Kind::House) };
        };
        if let Some((_, goods, _)) = libanysky::rules::people::upgrade(level) {
            for (good, n) in goods {
                if self.w.stock[good as usize] < i32::from(n) {
                    self.waits = format!("a better house needs {good:?}");
                    self.buy(good, i32::from(n) + 4);
                    return false;
                }
            }
        }
        self.w.run(Command::Upgrade { building }).is_ok()
    }

    /// Work on the next step. True once it is done.
    fn step(&mut self, step: Step) -> bool {
        match step {
            Step::Have(site, kind, n) => {
                if !self.enter(site) {
                    return false;
                }
                if self.w.count(kind) >= n {
                    return true;
                }
                self.build(kind);
                false
            }
            Step::Study(topic) => {
                self.enter(Site::Home);
                if self.w.knows(topic) {
                    return true;
                }
                match self.w.run(Command::Study(topic)) {
                    Err(Refused::Missing(good)) => {
                        let n = libanysky::rules::research::TOPICS[topic as usize].goods.iter().find(|t| t.0 == good).map_or(0, |t| t.1);
                        self.buy(good, i32::from(n));
                        self.waits = format!("{topic:?} needs {good:?}");
                    }
                    Err(e) => self.waits = format!("{topic:?}: {e:?}"),
                    Ok(()) => {}
                }
                false
            }
            Step::Settle(site) => {
                self.enter(Site::Home);
                if self.w.isle_at(site).is_some() {
                    return true;
                }
                match self.w.run(Command::Found(site)) {
                    Err(Refused::Missing(good)) => {
                        let n = site.place().goods.iter().find(|t| t.0 == good).map_or(0, |t| t.1);
                        self.buy(good, i32::from(n));
                        self.waits = format!("{site:?} needs {good:?}");
                    }
                    Err(e) => self.waits = format!("{site:?}: {e:?}"),
                    Ok(()) => {}
                }
                false
            }
            Step::Line(class, from, to, out, back) => {
                if !self.enter(from) {
                    return false;
                }
                let there = self.w.isle_at(to).unwrap_or(u8::MAX);
                match self.w.run(Command::Ship { class, to: there }) {
                    Ok(()) => {
                        let ship = self.w.ships.iter().rposition(Option::is_some).unwrap() as u16;
                        for (list, way) in [(out, 1), (back, 2)] {
                            for good in list {
                                self.w.run(Command::Cargo { ship, good: *good, way }).unwrap();
                            }
                        }
                        true
                    }
                    Err(e) => {
                        if let Refused::Missing(good) = e {
                            let n = class.design().goods.iter().find(|t| t.0 == good).map_or(0, |t| t.1);
                            self.buy(good, i32::from(n));
                        }
                        self.waits = format!("{class:?} to {to:?}: {e:?}");
                        false
                    }
                }
            }
            Step::People(level, n) => {
                self.enter(Site::Home);
                if self.w.settlers(level) >= n {
                    return true;
                }
                let places: u32 = self.w.all().filter(|(_, b)| b.kind == Kind::House && soon(b) >= level).map(|(_, b)| u32::from(beds(soon(b)))).sum();
                if places < n + 6 {
                    self.lift(level - 1);
                } else {
                    self.waits = format!("people of level {level}: {}", self.w.settlers(level));
                }
                false
            }
            Step::Fly(mission, n) => {
                if self.w.flown[mission as usize] >= n {
                    return true;
                }
                if self.enter(mission.plan().from) {
                    if let Err(e) = self.w.run(Command::Launch(mission)) {
                        if let Refused::Missing(good) = e {
                            if self.w.site != Site::Orbit {
                                self.buy(good, 120);
                            }
                            // And the works at home make more of it.
                            let text = format!("{mission:?}: {e:?}");
                            self.enter(Site::Home);
                            if !self.waits_long() {
                                self.seen.clear();
                                self.more(good, 1);
                            }
                            self.waits = text;
                            return false;
                        }
                        if e != Refused::Busy || self.waits.is_empty() {
                            self.waits = format!("{mission:?}: {e:?}");
                        }
                    }
                }
                false
            }
            Step::Stock(site, good, n) => {
                let here = self.w.isle_at(site).map_or(0, |k| self.w.stock_of(k)[good as usize]);
                self.waits = format!("{good:?} at {site:?}: {here} of {n}");
                here >= n
            }
        }
    }

    /// Play until the last step is done or so many hours have passed. Every
    /// ten seconds there is time for one hand.
    pub fn play(&mut self, hours: u64) -> bool {
        let mut last = 0;
        while self.at < self.steps.len() {
            if self.w.now > hours * 3_600_000 {
                return false;
            }
            for k in 0..self.w.isles.len() as u8 {
                self.w.visit(k);
                // Hire the mobile crew for worn equipment and request emergency help for failures.
                for target in self.w.repair_list() {
                    if self.w.condition(target) <= 50 && !self.w.repair_busy(target) {
                        if self.w.repair_action(target, 2).is_err() {
                            let _ = self.w.repair_action(target, 1);
                        }
                    }
                }
                self.care();
            }
            self.waits.clear();
            while self.at < self.steps.len() && self.step(self.steps[self.at]) {
                let t = self.w.now / 1000;
                self.log.push(format!("{t:>6} step {:?}", self.steps[self.at]));
                self.at += 1;
            }
            self.w.advance(10_000);
            self.w.notes.clear();
            for (n, g) in goals::GOALS.iter().enumerate() {
                if !self.reached.iter().any(|r| r.0 == n) && (g.reached)(&self.w) {
                    self.reached.push((n, self.w.now / 1000));
                }
            }
            if self.w.now / 600_000 > last {
                last = self.w.now / 600_000;
                self.w.visit(0);
                let w = &self.w;
                self.log.push(format!("{:>6} -- {} crowns, {} buildings, {:?} people, hands {:?}, weight {:?}, waits: {}", w.now / 1000, w.crowns, w.everyone().count(), [1, 2, 3, 4].map(|l| w.people(l)), w.hands, w.weight(), self.waits));
                for k in 1..w.isles.len() as u8 {
                    let s: Vec<String> = goods::ALL.into_iter().map(|g| (g, w.stock_of(k)[g as usize])).filter(|t| t.1 > 0).map(|t| format!("{:?} {}", t.0, t.1)).collect();
                    self.log.push(format!("       >> {:?}: {}", w.site_of(k), s.join(" ")));
                }
                let stock: Vec<String> = goods::ALL.into_iter().map(|g| format!("{:?} {}", g, w.stock[g as usize])).collect();
                let nets: Vec<_> = w.nets.iter().map(|n| (n.demand, n.share)).collect();
                let kinds: Vec<String> = kinds::ALL.into_iter().filter(|k| w.count(*k) > 0).map(|k| {
                    let why: Vec<_> = w.all().filter(|(_, b)| b.kind == k).filter_map(|(n, _)| goals::trouble(w, n)).collect();
                    format!("{k:?} {}{}", w.count(k), why.first().map_or(String::new(), |y| format!(" ({}x {} {:?})", why.len(), y.0, y.1)))
                }).collect();
                self.log.push(format!("       :: {}", kinds.join(", ")));
                self.log.push(format!("       .. room {}, {}, nets {nets:?}", w.room(), stock.join(" ")));
            }
        }
        true
    }
}
