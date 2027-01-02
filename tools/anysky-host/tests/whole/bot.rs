//! Somebody who plays from the first condenser to the farship. It knows
//! nothing but the rules: it builds what the next step needs, and more of
//! whatever is short.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::rc::Rc;

use libanysky::rules::goods::{self, Good};
use libanysky::rules::island::{index, inside, place, Ground, Top, CABLE, PIECE, PIPE, SIDE};
use libanysky::rules::kinds::{self, Kind};
use libanysky::rules::land::Lie;
use libanysky::rules::mood::{apart, comforts};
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

/// The price of a road to each field, and the field before it.
type Ways = (Vec<u32>, Vec<usize>);

pub struct Bot {
    found: RefCell<Option<((u8, u32), Rc<Ways>)>>,
    /// What found no place, as long as nobody builds.
    full: RefCell<(u8, u32, Vec<(Kind, Option<[i32; 2]>)>)>,
    pub w: World,
    steps: Vec<Step>,
    pub at: usize,
    /// When each goal of the game was reached, in seconds.
    pub reached: Vec<(usize, u64)>,
    pub log: Vec<String>,
    waits: String,
    /// The next depot belongs here.
    near: Option<[i32; 2]>,
    /// Builds nothing for everybody, not even a yard for the waste.
    pub private: bool,
    /// When something was last built on each isle.
    built: [u64; 9],
    /// Who has been looked at in this round.
    seen: Vec<u16>,
    /// Houses with no room around them for a place to go to.
    narrow: Vec<[i32; 2]>,
    /// What found no place in any way, for this state of the isle and step.
    stuck: Vec<(u8, u32, Kind, Option<[i32; 2]>, usize)>,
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
    pub fn new(w: World, steps: Vec<Step>) -> Bot {
        Bot { found: RefCell::default(), full: RefCell::default(), w, steps, at: 0, reached: Vec::new(), log: Vec::new(), waits: String::new(), near: None, private: false, built: [0; 9], seen: Vec::new(), narrow: Vec::new(), stuck: Vec::new(), rescue: false }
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
    /// What it costs to get a road to each field from the first depot, and from
    /// where one comes. Slopes are fine where the edges meet, sky is bridged.
    fn ways(&self) -> Rc<Ways> {
        // Nothing moves as long as nobody builds.
        let now = (self.w.here, self.w.changed);
        if let Some((_, ways)) = self.found.borrow().as_ref().filter(|f| f.0 == now) {
            return ways.clone();
        }
        let ways = Rc::new(self.search());
        *self.found.borrow_mut() = Some((now, ways.clone()));
        ways
    }
    fn search(&self) -> Ways {
        let w = &self.w;
        let mut cost = vec![u32::MAX; w.fields.len()];
        let mut back = vec![usize::MAX; w.fields.len()];
        let mut open = BinaryHeap::new();
        let first = w.all().find(|(_, b)| b.kind == Kind::Depot).map(|b| b.1);
        for ([x, y], side) in first.iter().flat_map(|b| b.around()) {
            if w.field(x, y).top.road() && w.touches(x, y, (side + 2) % 4) {
                cost[index(x, y)] = 0;
                open.push(Reverse((0, index(x, y))));
            }
        }
        while let Some(Reverse((c, i))) = open.pop() {
            if c > cost[i] {
                continue;
            }
            let [x, y] = place(i);
            for side in 0..4 {
                let [a, b] = World::neighbour(x, y, side);
                if !inside(a, b) || w.field(a, b).building > 0 {
                    continue;
                }
                let f = w.field(a, b);
                let price = match f.ground {
                    _ if f.top.road() => 1,
                    _ if f.top != Top::Free => continue,
                    Ground::Water => continue,
                    // A fall or a dock is in the way: go around.
                    Ground::Sky if matches!(w.can_lay_platform(a, b), Err(Refused::Falls | Refused::Berth)) => continue,
                    // Its height is known only once it is there.
                    Ground::Sky if ROWS.contains(&b) || JOINS.contains(&a) => 30,
                    Ground::Sky => continue,
                    _ if ROWS.contains(&b) || JOINS.contains(&a) => 4,
                    _ => 7,
                };
                let sky = f.ground == Ground::Sky || w.field(x, y).ground == Ground::Sky;
                let lies = |x: i32, y: i32| matches!(w.lie(x, y), Lie::Flat | Lie::Ramp(_));
                if !sky && !(lies(a, b) && w.joins(x, y, side)) {
                    continue;
                }
                let k = index(a, b);
                if c + price < cost[k] {
                    (cost[k], back[k]) = (c + price, i);
                    open.push(Reverse((c + price, k)));
                }
            }
        }
        (cost, back)
    }

    /// The road grows until it is at this place.
    fn reach(&mut self, door: usize) -> bool {
        let ways = self.ways();
        let (cost, back) = (&ways.0, &ways.1);
        if cost[door] == u32::MAX {
            return false;
        }
        let mut list = vec![door];
        while back[list[list.len() - 1]] != usize::MAX {
            list.push(back[list[list.len() - 1]]);
        }
        if !list.into_iter().rev().all(|i| { let [x, y] = place(i); self.way(x, y) }) {
            return false;
        }
        // One net for all: lines may be missing on the first road, and from
        // times when nobody knew cables.
        let lines = if self.w.knows(Topic::Turbines) || self.w.knows(Topic::Wind) { PIPE | CABLE } else { PIPE };
        for i in (0..self.w.fields.len()).filter(|i| cost[*i] < u32::MAX && self.w.fields[*i].top.road() && self.w.fields[*i].above & lines != lines).collect::<Vec<_>>() {
            let [x, y] = place(i);
            self.way(x, y);
        }
        true
    }

    /// A place with solid ground below and the field where its road ends.
    fn place(&self, kind: Kind) -> Option<(i32, i32, usize)> {
        let now = (self.w.here, self.w.changed);
        {
            let mut full = self.full.borrow_mut();
            if (full.0, full.1) != now {
                *full = (now.0, now.1, Vec::new());
            }
            if full.2.contains(&(kind, self.near)) {
                return None;
            }
        }
        let [bw, bh] = kind.spec().size;
        let ways = self.ways();
        let cost = &ways.0;
        let mut best: Option<(i32, (i32, i32, usize))> = None;
        for (x, y) in (1..SIDE - bh).flat_map(|y| (1..SIDE - bw).map(move |x| (x, y))) {
            // The main roads stay free, if a road can go there at all.
            let main = |[a, b]: [i32; 2]| ROWS.contains(&b) || JOINS.contains(&a);
            let b = Building::new(kind, x, y, 0);
            if b.fields().any(|[a, c]| self.w.field(a, c).building > 0 || self.w.field(a, c).top != Top::Free || (main([a, c]) && cost[index(a, c)] < u32::MAX)) {
                continue;
            }
            // A place to go to is of no use far away.
            if kind.leisure() && self.near.is_some_and(|[a, b]| (x - a).abs().max((y - b).abs()) > 7) {
                continue;
            }
            let Ok(floor) = self.w.floor_for(kind, b.fields()) else { continue };
            // A road that is there or on a main row is better than a new one.
            let door = b.around().filter(|([a, c], side)| self.w.field(*a, *c).ground != Ground::Sky && self.w.rim(*a, *c, side + 2).iter().all(|l| l.abs_diff(floor) <= 1)).map(|([a, c], _)| (cost[index(a, c)], index(a, c))).min();
            let Some((far, door)) = door.filter(|d| d.0 < u32::MAX) else { continue };
            let row = ROWS.iter().position(|r| *r == place(door)[1]);
            let score = far.min(400) as i32 / 8 + match self.near {
                Some([a, b]) => (x - a).abs() + (y - b).abs() + if row.is_some() { 0 } else { 9 },
                None => row.map_or(40 + (y + bh / 2 - M).abs(), |r| r as i32 * 7) + (x + bw / 2 - M).abs(),
            };
            if best.is_some_and(|b| score >= b.0) || self.w.can_build(kind, x, y, 0).is_err() {
                continue;
            }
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
            let score = score + 40 * bad.min(5) as i32;
            if best.is_none_or(|b| score < b.0) {
                best = Some((score, (x, y, door)));
            }
        }
        // The weight changes without any building.
        if best.is_none() {
            self.full.borrow_mut().2.push((kind, self.near));
        }
        best.map(|b| b.1)
    }

    /// More ground at the nearest place where a road gets onto it, over the
    /// sky or on posts above a slope.
    fn grow(&mut self) -> bool {
        let w = &self.w;
        let ways = self.ways();
        let cost = &ways.0;
        let mut best: Option<(i32, i32, i32)> = None;
        for (x, y) in (0..SIDE / PIECE).flat_map(|y| (0..SIDE / PIECE).map(move |x| (x * PIECE, y * PIECE))) {
            if w.can_lay_platform(x, y).is_err() {
                continue;
            }
            let all = || (0..PIECE * PIECE).map(|i| [x + i % PIECE, y + i / PIECE]);
            let level = w.deck_level(x, y);
            let sky = all().filter(|[a, b]| w.field(*a, *b).ground == Ground::Sky).count();
            let gain = if sky > 0 { sky } else { all().filter(|[a, b]| w.field(*a, *b).ground == Ground::Rock && w.lie(*a, *b) != Lie::Flat).count() };
            let reached = all().flat_map(|[a, b]| (0..4u8).map(move |s| (World::neighbour(a, b, s), s))).any(|([a, b], s)| {
                inside(a, b) && !(x..x + PIECE).contains(&a) | !(y..y + PIECE).contains(&b) && cost[index(a, b)] < u32::MAX && w.field(a, b).ground != Ground::Sky && w.rim(a, b, s + 2) == [level; 2]
            });
            if gain < 6 || !reached {
                continue;
            }
            let [a, b] = self.near.unwrap_or([M, M]);
            let row = ROWS.iter().position(|r| (y..y + PIECE).contains(&(r - 2)) || (y..y + PIECE).contains(&(r + 2)));
            let score = match self.near {
                Some(_) => (x + 2 - a).abs() + (y + 2 - b).abs(),
                None => row.map_or(70, |r| r as i32 * 7) + (x + 2 - M).abs(),
            } - gain as i32 / 2;
            if best.is_none_or(|b| score < b.0) {
                best = Some((score, x, y));
            }
        }
        if best.is_none() { self.waits.push_str(" and no place for a platform"); }
        best.is_some_and(|(_, x, y)| self.platform(x, y))
    }

    /// A depot goes, where there are plenty of them.
    fn fewer_depots(&mut self) -> bool {
        if self.w.count(Kind::Depot) * 12 < self.w.all().count() {
            return false;
        }
        let goal = self.near.unwrap_or([M, M]);
        let Some((x, y)) = self.w.all().filter(|(_, b)| b.kind == Kind::Depot).min_by_key(|(_, b)| (b.x - goal[0]).abs() + (b.y - goal[1]).abs()).map(|(_, b)| (b.x, b.y)) else { return false };
        self.w.run(Command::Clear { x, y }).is_ok()
    }

    /// The isle is full: for what the next step needs, small works and houses
    /// go. All of it is paid back, and they can stand elsewhere.
    fn make_room(&mut self, kind: Kind) -> bool {
        // Without lifters nothing else can be built at all, and
        // ships bring what there is no room to make.
        if !kind.leisure() && !matches!(kind, Kind::Lifter | Kind::Dock) && !matches!(self.steps[self.at], Step::Have(_, k, _) if k == kind) {
            return kind != Kind::Depot && self.fewer_depots();
        }
        let w = &self.w;
        let [bw, bh] = kind.spec().size;
        let ways = self.ways();
        let cost = &ways.0;
        let mut best: Option<(usize, Vec<[i32; 2]>)> = None;
        for (x, y) in (1..SIDE - bh).flat_map(|y| (1..SIDE - bw).map(move |x| (x, y))) {
            if kind.leisure() && self.near.is_some_and(|[a, b]| (x - a).abs().max((y - b).abs()) > 7) {
                continue;
            }
            let b = Building::new(kind, x, y, 0);
            let mut gone: Vec<[i32; 2]> = Vec::new();
            let free = b.fields().all(|[a, c]| {
                let f = w.field(a, c);
                // The main roads are kept free.
                if ROWS.contains(&c) || JOINS.contains(&a) {
                    return false;
                }
                match f.building.checked_sub(1).and_then(|n| w.building(n)) {
                    Some(o) => {
                        if !gone.contains(&[o.x, o.y]) {
                            gone.push([o.x, o.y]);
                        }
                        matches!(o.kind, Kind::Condenser | Kind::Tank | Kind::Press | Kind::Catcher | Kind::Depot) || o.kind == Kind::House && o.level == 1
                    }
                    None => matches!(f.ground, Ground::Rock | Ground::Deck) && f.top == Top::Free,
                }
            });
            if !free || kind.spec().edge && !b.around().any(|([a, c], _)| w.field(a, c).ground == Ground::Sky) {
                continue;
            }
            let Ok(floor) = w.floor_for(kind, b.fields()) else { continue };
            if b.around().any(|([a, c], side)| cost[index(a, c)] < u32::MAX && w.rim(a, c, side + 2).iter().all(|l| l.abs_diff(floor) <= 1)) && best.as_ref().is_none_or(|b| gone.len() < b.0) {
                best = Some((gone.len(), gone));
            }
        }
        best.is_some_and(|(_, gone)| gone.into_iter().all(|[x, y]| self.w.run(Command::Clear { x, y }).is_ok()))
    }

    fn buy(&mut self, good: Good, n: i32) {
        if !good.traded() {
            return;
        }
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
        // The last tons belong to the fire of cold lifters.
        let cold = self.w.all().find(|(_, b)| b.kind == Kind::Lifter && b.rate < 900).map(|b| b.0);
        let spare = if self.w.knows(Topic::Lift) && !(kind == Kind::Boiler && cold.is_some()) { 40 } else { 0 };
        if tons + self.w.burden(kind) + spare > most && self.w.burden(kind) > 0 {
            let help = if self.w.site == Site::Orbit { Kind::Radiator } else { Kind::Lifter };
            self.waits = format!("{kind:?} is too heavy");
            // More kettles are of no use without more fire.
            if let Some(n) = cold {
                if kind == Kind::Boiler {
                    // A depot less, and there is weight for the fire.
                    return self.fewer_depots() || self.throttle();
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
        let mut spot = self.place(kind);
        if spot.is_none() {
            self.waits = format!("no room for {kind:?} at {:?}", self.w.site);
            let now = (self.w.here, self.w.changed, kind, self.near, self.at);
            if self.stuck.contains(&now) {
                return false;
            }
            // Before somebody else takes the place.
            if self.grow() || self.make_room(kind) {
                spot = self.place(kind);
            } else if self.waits.ends_with("for a platform") {
                self.stuck.retain(|s| (s.0, s.1) == (now.0, now.1));
                self.stuck.push(now);
            }
        }
        let Some((x, y, door)) = spot else { return false };
        if !self.reach(door) {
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
            for good in goods::ALL.into_iter().filter(|good| good.traded()) {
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
        // One sweeper is not enough for a city.
        if self.w.council.heaps.len() > 20 && self.w.crowns > 3000 {
            let office = self.w.council_here().map(|c| c.0);
            if office.is_some_and(|n| self.w.run(Command::UpgradeCouncil(n)).is_ok()) {
                return true;
            }
        }
        // Bins that stay full make people unhappy: one yard is not enough for them.
        if !self.private && self.w.knows(Topic::Cleaning) && self.w.crowns > 1600 && self.full_bins() * 5 > self.w.count(Kind::House)
            && self.w.count(Kind::WasteYard) as u32 * 100 < self.w.living() {
            // The window of a house says when no van gets there: then the yard goes beside it.
            self.near = self.w.all().find(|(n, b)| b.kind == Kind::House && self.w.way_to_depot(*n).is_some() && !self.w.collected(*n)).map(|(_, b)| [b.x, b.y]);
            let done = self.build(Kind::WasteYard);
            self.near = None;
            if done {
                return true;
            }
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

    fn full_bins(&self) -> usize {
        self.w.all().filter(|(n, b)| b.kind == Kind::House && self.w.bin_fill(*n) >= 1000).count()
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
        if self.w.crowns > 3000 && good.traded() && good.price() < 60 {
            let short = self.w.orders[good as usize].deal == Deal::Buy && self.w.stock[good as usize] < 20;
            self.buy(good, 100 + kept);
            // A ship brings 40 pieces and comes every three minutes.
            if short && self.w.site == Site::Home && self.w.crowns > 15_000 && self.w.count(Kind::Dock) < 3 && self.build(Kind::Dock) {
                return true;
            }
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
        let best = self.w.all().filter(|(n, b)| b.kind == Kind::House && b.level == level && !self.narrow.contains(&[b.x, b.y])).max_by_key(|(n, b)| (self.w.noise(*n).is_none(), b.people, b.mood)).map(|b| b.0);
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
            let at = [b.x, b.y];
            self.near = Some(at);
            let done = self.build(kind);
            if !done && self.waits.starts_with("no room") {
                self.narrow.push(at);
            }
            self.near = None;
            return done;
        }
        // It has all it can get and is not happy enough yet: something nice to look at.
        let b = self.w.building(n).unwrap();
        if b.mood < 75 && self.w.decoration_bonus(n) < 16 {
            let at = [b.x, b.y];
            for kind in kinds::ALL.into_iter().filter(|k| k.decoration() && k.spec().needs.is_none_or(|t| self.w.knows(t))).collect::<Vec<_>>() {
                let seen = self.w.all().any(|(_, d)| d.kind == kind && apart(self.w.building(n).unwrap(), d) <= kind.reach());
                if !seen {
                    self.near = Some(at);
                    let done = self.build(kind);
                    self.near = None;
                    return done;
                }
            }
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
            // Somebody has to learn before that, where there is more room.
            let some = self.w.all().any(|(_, b)| b.kind == Kind::House && (b.raise.is_some() && soon(b) == level || b.level == level && !self.narrow.contains(&[b.x, b.y])));
            let count = self.w.all().filter(|(_, b)| b.kind == Kind::House && b.level == level).count();
            if !some && count > 5 {
                self.narrow.clear();
                return false;
            }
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

    /// The isle in letters: heights, and which places a road can reach.
    fn map(&self) -> String {
        let ways = self.ways();
        let cost = &ways.0;
        let line = |y: i32| (0..SIDE).map(|x| {
            let f = self.w.field(x, y);
            match f.ground {
                _ if f.building > 0 => format!("{:.2}", format!("{:?}", self.w.building(f.building - 1).unwrap().kind)),
                _ if f.top.road() => "==".into(),
                Ground::Sky => "  ".into(),
                Ground::Water => "~~".into(),
                _ => format!("{:x}{}", self.w.corners(x, y)[0], match self.w.lie(x, y) { _ if cost[index(x, y)] < u32::MAX => '.', Lie::Flat => ' ', Lie::Ramp(_) => '/', _ => '^' }),
            }
        }).collect::<String>() + "\n";
        (0..SIDE).map(line).collect()
    }

    /// Play until the last step is done or so many hours have passed. Every
    /// ten seconds there is time for one hand.
    pub fn play(&mut self, hours: u64) -> bool {
        let (mut last, mut since) = (0, 0);
        while self.at < self.steps.len() {
            // Two hours without a step forward: that will not change any more.
            if self.w.now > hours * 3_600_000 || self.w.now > since + 7_200_000 {
                self.w.visit(0);
                self.log.push(self.map());
                return false;
            }
            for k in 0..self.w.isles.len() as u8 {
                self.w.visit(k);
                // Hire the mobile crew for worn equipment and request emergency help for failures.
                for target in self.w.repair_list() {
                    if self.w.condition(target) <= 50 && !self.w.repair_busy(target) {
                        // One call at a time: each costs money that the next step needs.
                        if self.w.repair_action(target, 2).is_err() && self.w.call_eta(target) <= 30_000 {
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
                since = self.w.now;
            }
            self.w.advance(10_000);
            self.w.notes.clear();
            for (n, g) in goals::GOALS.iter().enumerate() {
                if !self.reached.iter().any(|r| r.0 == n) && (g.reached)(&self.w) {
                    self.reached.push((n, self.w.now / 1000));
                }
            }
            if self.w.now / 600_000 > last {
                // Whatever there is by now, it must be possible to go on later.
                self.w.visit(0);
                let saved = libanysky::rules::save::write(&mut self.w);
                assert!(libanysky::rules::save::read(&saved).is_some(), "cannot be loaded after {} minutes", self.w.now / 60_000);
                // To look at the town: TOWN=folder
                if let Ok(folder) = std::env::var("TOWN") {
                    std::fs::write(format!("{folder}/{}-{}.save", self.w.seed, last * 10), saved).unwrap();
                }
                last = self.w.now / 600_000;
                self.w.visit(0);
                let w = &self.w;
                self.log.push(format!("{:>6} -- {} crowns, {} buildings, {:?} people, hands {:?}, weight {:?}, waits: {}", w.now / 1000, w.crowns, w.everyone().count(), [1, 2, 3, 4].map(|l| w.people(l)), w.hands, w.weight(), self.waits));
                let moods: Vec<u32> = w.all().filter(|(_, b)| b.kind == Kind::House).map(|(_, b)| u32::from(b.mood)).collect();
                self.log.push(format!("       ## mood {}, {} of {} bins full, {} without a van, {} yards, {} heaps, office {:?}", moods.iter().sum::<u32>() / moods.len().max(1) as u32, self.full_bins(), moods.len(),
                    w.all().filter(|(n, b)| b.kind == Kind::House && !w.collected(*n)).count(), w.count(Kind::WasteYard), w.council.heaps.len(), w.council_here().map(|c| c.1.level)));
                for (n, b) in w.all().filter(|(_, b)| b.kind == Kind::House && b.level > 1) {
                    self.log.push(format!("       #{} at {:?}: {} people, mood {}, lacks {:?}, noise {:?}, tidy {:?}, {} for decoration, {:?}", b.level, [b.x, b.y], b.people, b.mood,
                        w.lacks(n), w.noise(n).map(|m| w.building(m).unwrap().kind), w.tidiness(n), w.decoration_bonus(n), w.can_upgrade(n)));
                }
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
