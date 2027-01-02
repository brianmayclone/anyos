//! The state of the game and the passing of time.

use alloc::vec::Vec;

use super::bench::Plan;
use super::cards::Deck;
use super::carts::Cart;
use super::earth::Dig;
use super::energy::Net;
use super::goods::{self, Good};
use super::island::{self, Field, Ground, AROUND};
use super::kinds::{holds, wants, Kind};
use super::rails::{Line, Train};
use super::research::Topic;
use super::time::{Calendar, Event};
use super::links::Link;
use super::lotse::{Lotse, Rule};
use super::people::NEED;
use super::pleas::{Feast, Plea};
use super::ships::{Class, Ship};
use super::sites::{self, Isle, Site};
use super::space::{self, Mission};
use super::trade::Order;
use super::Refused;

/// A round that has begun. `left` counts thousandths of milliseconds at full
/// speed, `rate` is the speed in thousandths since `since`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Work {
    pub left: u64,
    pub since: u64,
    pub rate: u16,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Building {
    pub kind: Kind,
    /// Which plan in the shared book it was built from.
    pub plan: Option<u8>,
    pub x: i32,
    pub y: i32,
    pub turn: u8,
    pub on: bool,
    /// Material and finished goods in the order of the recipe.
    pub has: [u16; 3],
    pub done: [u16; 3],
    /// On the way here by cart.
    pub coming: [u16; 3],
    pub work: Option<Work>,
    pub stamp: u32,
    /// Speed it would run at now, 0 to 1000.
    pub rate: u16,
    /// House level or excavator model, starting at one.
    pub level: u8,
    /// Since when and until when it is rebuilt for the next level.
    pub raise: Option<(u64, u64)>,
    pub people: u16,
    pub hunger: [u32; NEED],
    pub content: u16,
    /// Which comforts there are around it, and how content they are, 0 to 100.
    pub quarter: u8,
    pub mood: u8,
    pub education: super::education::Education,
    /// Only in depots.
    pub carts: Vec<Cart>,
    /// Buildings along the roads: number, way in fields and the fields.
    pub reach: Vec<(u16, u16, Vec<[i32; 2]>)>,
    /// What the crane of a station reaches, the fields of a tractor and the
    /// tractor of a field. Not saved.
    pub near: Vec<u16>,
    /// Steps the stream falls beside a water wheel, for this wheel alone. Not saved.
    pub fall: u8,
    /// Fields of the lake a screw fills. Not saved.
    pub pool: u16,
    /// When the last trader came, only at docks.
    pub visit: Option<u64>,
    /// Kilojoules in a store.
    pub charge: u32,
    /// Which task of LOTSE stopped it, plus one. 9 is a rule, 10 a punched card.
    pub paused: u8,
    /// The isle and the good its drones fly for.
    pub relay: Option<(u8, Good)>,
    /// A fusion chamber from an older game with no room for the new size.
    pub small: bool,
}

impl Building {
    pub fn new(kind: Kind, x: i32, y: i32, turn: u8) -> Self {
        Building {
            kind, plan: None, x, y, turn, on: true, has: [0; 3], done: [0; 3], coming: [0; 3], work: None, stamp: 0, rate: 0, level: 1, raise: None,
            people: 0, hunger: [0; NEED], content: 0, quarter: 0, mood: 0, education: Default::default(), carts: Vec::new(), reach: Vec::new(), near: Vec::new(), fall: 0, pool: 0, visit: None, charge: 0, paused: 0, relay: None, small: false,
        }
    }
    /// Whether what it has made keeps it from making more. A waste yard goes on
    /// as long as it has room for one half of the waste.
    pub fn clogged(&self, r: &super::kinds::Recipe) -> bool {
        let full = r.gives.iter().enumerate().filter(|(i, t)| self.done[*i] + t.1 > holds(self.kind, t.0)).count();
        full > 0 && (self.kind != Kind::WasteYard || full == r.gives.len())
    }
    pub fn size(&self) -> [i32; 2] {
        if self.small { super::chamber::SMALL } else { self.kind.size(self.turn) }
    }
    pub fn fields(&self) -> impl Iterator<Item = [i32; 2]> {
        let ([w, h], x, y) = (self.size(), self.x, self.y);
        (0..w * h).map(move |i| [x + i % w, y + i / w])
    }
    /// The fields around it with the side they are on.
    pub fn around(&self) -> impl Iterator<Item = ([i32; 2], u8)> {
        let ([w, h], x, y) = (self.size(), self.x, self.y);
        (0..h).map(move |i| ([x + w, y + i], 0))
            .chain((0..w).map(move |i| ([x + i, y + h], 1)))
            .chain((0..h).map(move |i| ([x - 1, y + i], 2)))
            .chain((0..w).map(move |i| ([x + i, y - 1], 3)))
            .filter(|(p, _)| island::inside(p[0], p[1]))
    }
    /// How far the current round is, 0 to 1.
    pub fn progress(&self, now: u64) -> f32 {
        let (Some(w), Some(r)) = (self.work, &self.kind.spec().recipe) else { return 0.0 };
        let left = w.left.saturating_sub(now.saturating_sub(w.since) * u64::from(w.rate));
        1.0 - left as f32 / (r.ms as f32 * 1000.0)
    }
    /// How far the work on a better house is, 0 to 1.
    pub fn raising(&self, now: u64) -> Option<f32> {
        self.raise.map(|(since, until)| (now.saturating_sub(since) as f32 / until.saturating_sub(since).max(1) as f32).min(1.0))
    }
    pub fn runs(&self) -> bool {
        match self.kind {
            Kind::Heart | Kind::Depot | Kind::Dock | Kind::House | Kind::Lab | Kind::Station | Kind::Radiator => true,
            Kind::SteamTank | Kind::Battery | Kind::Screw => self.charge > 0,
            _ if self.kind.spec().recipe.is_some() => self.work.is_some_and(|w| w.rate > 0),
            _ => self.rate > 0,
        }
    }
}

/// Something the player should hear about.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Note {
    Studied(Topic),
    Traded(i64),
    Storm(u8),
    Calm,
    Broke,
    /// The research ship saw a new isle, or found a wreck.
    Sighted(Site),
    Found(Good, u16),
    Settled(Site),
    /// They found old cards there.
    Stack(Site),
    Launched(Class),
    Flown(Mission),
    Wish(u8),
    /// LOTSE began something of its own, or has finished it.
    Project(bool),
    /// People somewhere ask for something, number in `WISHES`.
    Plea(Site, u8),
    /// All earthworks are done.
    Dug,
    /// The makerspaces have an idea.
    Idea,
    /// The dowser is done.
    Dowsed(super::springs::Pull),
    /// From now on there is waste: a town from before the bins was opened.
    Litter,
    /// Enough people live there, and they would like a town office.
    Office(Site),
    /// A project of the town office has begun, or there was not enough to pay for it.
    Service(Site, u8, bool),
    /// Somebody fell sick where everybody was well.
    Sick(Site),
    /// What there was on the day before: see `annals::DAILY`.
    Morning(Site, [u32; super::annals::DAILY.len()]),
    /// What the watch of an isle has to tell.
    Watch(Site, super::security::Tale),
    /// The office tells what the last year was like.
    Annual(Site),
}

pub struct World {
    pub seed: u32,
    pub season_origin: u64,
    pub farming: super::crops::Farming,
    pub maintenance: super::maintenance::Maintenance,
    pub observatory: super::observatory::Observatory,
    pub paper: super::paper::Paper,
    pub springs: super::springs::Springs,
    pub waste: super::waste::Waste,
    pub council: super::council::Council,
    pub projects: super::projects::Projects,
    pub annals: super::annals::Annals,
    pub health: super::health::Health,
    pub security: super::security::Security,
    /// Milliseconds since the island was settled.
    pub now: u64,
    pub crowns: i64,
    pub stock: [i32; goods::COUNT],
    pub fields: Vec<Field>,
    /// Heights of the corners between the fields.
    pub land: Vec<u8>,
    /// What the excavators still have to do, and ways that do not follow the ground.
    pub digs: Vec<Dig>,
    pub links: Vec<Link>,
    pub buildings: Vec<Option<Building>>,
    pub known: u64,
    pub studying: Option<(Topic, u64, u64)>,
    pub orders: [Order; goods::COUNT],
    /// All that was ever made, for reports and goals.
    pub made: [u64; goods::COUNT],
    pub earned: i64,
    pub trains: Vec<Option<Train>>,
    pub calendar: Calendar,
    pub notes: Vec<Note>,
    // What follows from the rest is not saved.
    pub nets: Vec<Net>,
    pub lines: Vec<Line>,
    /// Number of the line at each field plus one.
    pub(super) parts: Vec<u16>,
    /// Hands for each job of the two levels, in thousandths.
    pub hands: [u16; 4],
    /// What carts leave in the depot of the first goods in `NEEDS`, so that
    /// machines never drink the water of those who work them.
    pub kept: [i32; NEED],
    pub storm: u8,
    pub changed: u32,
    /// The isle all of the above is about, its number and all the others.
    pub site: Site,
    pub here: u8,
    pub isles: Vec<Isle>,
    pub thinks: [i32; 2],
    pub plea: Option<Plea>,
    pub feast: Option<Feast>,
    pub(super) bundles: super::delivery::Bundles,
    pub rules: Vec<Rule>,
    /// The punched cards of this isle, large and small ones.
    pub decks: [Deck; 2],
    /// Which stacks LOTSE left behind have been read, one bit each.
    pub memories: u32,
    pub ships: Vec<Option<Ship>>,
    /// Settlers on their way: since when and until when.
    pub settling: [Option<(u64, u64)>; sites::COUNT],
    pub flights: [Option<(u64, u64)>; space::COUNT],
    pub flown: [u32; space::COUNT],
    pub lotse: Lotse,
    /// Measurements of the research ships.
    pub soundings: u32,
    /// What was invented, one bit each, and points towards the next idea.
    pub ideas: u32,
    pub sparks: u32,
    pub plans: Vec<Plan>,
    /// How the story ended, 0 while it goes on.
    pub ending: u8,
    /// The isle the player looks at while time passes on the others too.
    pub(super) looks: u8,
    /// For tests: flat isles as they were in old games.
    pub plain: bool,
    /// For tests: build without regard to weight and edge.
    pub anywhere: bool,
}

impl World {
    pub fn new(seed: u32) -> World {
        let (fields, land) = super::relief::isle(Site::Home, seed);
        World::on(seed, fields, land, false)
    }
    /// A world whose isles are small and flat, for tests with fixed places.
    pub fn plain(seed: u32) -> World {
        World::on(seed, island::home(seed), super::land::flat(), true)
    }
    fn on(seed: u32, fields: Vec<Field>, land: Vec<u8>, plain: bool) -> World {
        let mut w = World {
            season_origin: 0, farming: Default::default(), maintenance: Default::default(),
            observatory: Default::default(), paper: Default::default(), springs: Default::default(), waste: Default::default(), council: Default::default(), projects: Default::default(), annals: Default::default(), health: Default::default(), security: Default::default(),
            seed, now: 0, crowns: 1500, stock: [0; goods::COUNT], fields, land, digs: Vec::new(), links: Vec::new(), plain, buildings: Vec::new(), known: 0,
            studying: None, orders: [Order::default(); goods::COUNT], made: [0; goods::COUNT], earned: 0,
            trains: Vec::new(), lines: Vec::new(), parts: Vec::new(), calendar: Calendar::default(), notes: Vec::new(), nets: Vec::new(), hands: [250; 4], kept: [0; NEED], storm: 0, changed: 0, looks: 0, anywhere: false,
            site: Site::Home, here: 0, isles: alloc::vec![Isle::default()], thinks: [0; 2], plea: None, feast: None, bundles: Default::default(), rules: Vec::new(), decks: Default::default(), memories: 0, ships: Vec::new(), settling: [None; sites::COUNT],
            flights: [None; space::COUNT], flown: [0; space::COUNT], lotse: Lotse::default(), soundings: 0, ideas: 0, sparks: 0, plans: Vec::new(), ending: 0,
        };
        for (good, n) in [(Good::Steel, 90), (Good::Water, 20), (Good::Food, 20), (Good::Briquette, 10), (Good::Brass, 12), (Good::Gear, 4)] {
            w.stock[good as usize] = n;
        }
        let mid = island::SIDE / 2;
        w.found(Kind::Heart, mid - 1, mid - 1, 0);
        w.found(Kind::Depot, mid - 1, mid + 3, 0);
        for x in mid - 5..mid + 6 {
            let f = &mut w.fields[island::index(x, mid + 2)];
            if f.building == 0 {
                f.top = island::Top::Road;
            }
        }
        w.at(super::maintenance::INTERVAL, Event::Weather);
        w.at(60_000, Event::Minute);
        w.at(super::lotse::EVERY, Event::Think);
        w.lay_out();
        w.lay_veins();
        w
    }

    pub(super) fn at(&mut self, time: u64, event: Event) {
        self.calendar.push(time.max(self.now), self.here, event);
    }
    pub(super) fn viewing(&self) -> bool { self.here == self.looks }
    pub(super) fn say(&mut self, note: Note) {
        self.paper_note(note);
        if self.notes.len() < 32 {
            self.notes.push(note);
        }
    }
    pub fn field(&self, x: i32, y: i32) -> Field {
        if island::inside(x, y) { self.fields[island::index(x, y)] } else { Field::default() }
    }
    pub fn building(&self, n: u16) -> Option<&Building> {
        self.buildings.get(n as usize)?.as_ref()
    }
    pub(super) fn building_mut(&mut self, n: u16) -> Option<&mut Building> {
        self.buildings.get_mut(n as usize)?.as_mut()
    }
    pub fn all(&self) -> impl Iterator<Item = (u16, &Building)> {
        self.buildings.iter().enumerate().filter_map(|(i, b)| Some((i as u16, b.as_ref()?)))
    }
    pub fn count(&self, kind: Kind) -> usize {
        self.all().filter(|(_, b)| b.kind == kind).count()
    }
    /// How much of each good fits into the depots.
    pub fn room(&self) -> i32 {
        60 + 140 * self.count(Kind::Depot) as i32
    }
    pub fn people(&self, level: u8) -> u32 {
        self.all().filter(|(_, b)| b.kind == Kind::House && b.level == level).map(|(_, b)| u32::from(b.people)).sum()
    }
    /// Work for people who have learned this much.
    pub fn jobs(&self, crew: u8) -> u32 {
        self.all().filter(|(_, b)| b.on && b.kind.spec().crew == crew).map(|(_, b)| u32::from(b.kind.spec().workers)).sum()
    }
    /// What a building adds to `weight`.
    pub fn burden(&self, kind: Kind) -> i32 {
        if self.site == Site::Orbit { kind.spec().power } else { kind.spec().tons }
    }
    /// Tons on the island and tons it can carry. In orbit nothing weighs
    /// anything, there it is the heat and what the radiators give away.
    pub fn weight(&self) -> (i32, i32) {
        if self.site == Site::Orbit {
            let heat = self.all().map(|(_, b)| self.demand(b, true)).sum();
            return (heat, 100 + 150 * self.count(Kind::Radiator) as i32);
        }
        let decks = self.fields.iter().filter(|f| f.ground == Ground::Deck).count() as i32;
        let made = self.fields.iter().filter(|f| f.made).count() as i32 * super::reclaim::TONS;
        let tons: i32 = self.all().map(|(_, b)| b.kind.spec().tons).sum();
        let lifters: i32 = self.all().filter(|(_, b)| b.kind == Kind::Lifter).map(|(_, b)| 400 * i32::from(b.rate) / 1000).sum();
        (tons + decks / 2 + made, 700 + lifters)
    }

    /// Tons the island may carry with one more of this kind. What feeds the
    /// fire counts on lifters that are cold right now, or nobody could ever
    /// warm them again.
    pub fn may_carry(&self, kind: Kind) -> i32 {
        let (_, now) = self.weight();
        let helps = matches!(kind, Kind::Condenser | Kind::Tank | Kind::Press | Kind::Boiler | Kind::Kitchen | Kind::House | Kind::Depot);
        if helps && self.site != Site::Orbit { now.max(700 + 400 * self.count(Kind::Lifter) as i32) } else { now }
    }

    /// Put a building down without asking for anything.
    pub(super) fn found(&mut self, kind: Kind, x: i32, y: i32, turn: u8) -> u16 {
        let n = self.buildings.iter().position(Option::is_none).unwrap_or(self.buildings.len());
        if n == self.buildings.len() {
            self.buildings.push(None);
        }
        let b = Building::new(kind, x, y, turn);
        self.level_floor(&b);
        for [x, y] in b.fields() {
            self.fields[island::index(x, y)].building = n as u16 + 1;
        }
        self.buildings[n] = Some(b);
        let n = n as u16;
        match kind {
            Kind::House => self.at(self.now + 3000, Event::House(n)),
            Kind::School | Kind::Kindergarten => self.assign_classes(),
            Kind::Dock => self.at(self.now + 30_000, Event::Trader(n)),
            Kind::Weir => self.dam(n),
            Kind::BeamPump => self.drill(n),
            _ => {}
        }
        n
    }

    pub(super) fn pay(&mut self, crowns: i64, goods: &[(Good, u16)]) -> Result<(), Refused> {
        if self.crowns < crowns {
            return Err(Refused::Crowns);
        }
        if let Some((good, _)) = goods.iter().find(|(g, n)| self.stock[*g as usize] < i32::from(*n)) {
            return Err(Refused::Missing(*good));
        }
        self.crowns -= crowns;
        for (good, n) in goods {
            self.stock[*good as usize] -= i32::from(*n);
        }
        Ok(())
    }

    /// Something was built or removed: find out again what is connected.
    pub(super) fn lay_out(&mut self) {
        self.changed = self.changed.wrapping_add(1);
        self.share_fields();
        self.find_lines();
        self.find_nets();
        self.share_falls();
        self.share_lakes();
        self.share_water();
        self.maintenance_lines();
        self.find_ways();
        self.count_hands();
        self.share_energy();
        for n in 0..self.buildings.len() as u16 {
            self.begin(n);
            self.push_out(n);
        }
        self.share_energy();
    }

    /// Let time pass. Returns how many events happened.
    pub fn advance(&mut self, ms: u64) -> u64 {
        let end = self.now + ms;
        let mut count = 0;
        let here = self.here;
        self.looks = here;
        // Process the shared season boundary before any work at the same
        // instant, even for old saves whose clock is between minute ticks.
        let mut boundary = self.now + super::seasons::LENGTH - self.season_elapsed();
        loop {
            let Some((at, isle, event)) = self.calendar.pop_until(end.min(boundary - 1)) else {
                if boundary > end { break; }
                self.now = boundary;
                self.everywhere(|w| {
                    w.education_season();
                    w.close_books();
                    w.projects_season();
                    w.tend();
                    w.assign_classes();
                    w.count_hands();
                    w.share_energy();
                    w.farm_minute();
                });
                boundary += super::seasons::LENGTH;
                continue;
            };
            self.now = at;
            self.enter(isle);
            count += 1;
            match event {
                Event::Done(n, stamp) => self.finish(n, stamp),
                Event::Belt(i) => self.belt_end(i as usize),
                Event::Cart(n, c) => self.cart(n, c),
                Event::Truck(n, c) => self.truck(n, c),
                Event::Way(n, c) => self.reconsider(n, usize::from(c)),
                Event::House(n) => self.live(n),
                Event::Raised(n) => self.raised(n),
                Event::Paper(n) => self.hand_over(n),
                Event::Weather => self.weather(),
                Event::Minute => self.minute(),
                Event::Trader(n) => self.trader(n),
                Event::Studied => self.studied(),
                Event::Train(n) => self.train_event(n),
                Event::Ship(n) => self.ship_event(n),
                Event::Settle(n) => Site::from(n).into_iter().for_each(|s| self.settle(s)),
                Event::Flight(n) => space::ALL.get(n as usize).into_iter().for_each(|m| self.landed(*m)),
                Event::Dowsed => self.dowsed(),
                Event::Van(n) => self.van(n),
                Event::Swept(n) => self.swept(n),
                Event::Care(n) => self.care(n),
                Event::Rescue(n) => self.rescue(n),
                Event::Patrol(n) => self.patrol(n),
                Event::Crime => self.crime(),
                Event::Sleuth(n) => self.sleuth(n),
                Event::Think => self.think(),
            }
        }
        self.enter(here);
        self.now = end;
        count
    }

    /// Time that passed while the game was closed.
    pub fn catch_up(&mut self, ms: u64) -> u64 {
        let hours = if self.knows(Topic::LongShift) { 24 } else { 8 };
        let ms = ms.min(hours * 3_600_000);
        self.advance(ms);
        ms
    }

    fn weather(&mut self) {
        let old_storm = self.storm;
        let storm = self.storm_at(self.now);
        if storm != self.storm {
            if storm == 0 && self.here == self.looks {
                self.say(Note::Calm);
            }
            self.storm = storm;
        }
        self.fill_stores();
        self.wake_diggers();
        if self.all().any(|(_, b)| matches!(b.kind, Kind::SynthHall | Kind::BusYard)) {
            self.count_hands();
        }
        self.maintenance_weather(old_storm);
        self.share_energy();
        self.observatory_tick();
        self.read_decks();
        for n in 0..self.buildings.len() as u16 {
            if self.building(n).is_some_and(|b| b.kind == Kind::Depot) {
                self.wake_around(n);
            }
        }
        self.at(self.now + super::maintenance::INTERVAL, Event::Weather);
    }

    fn minute(&mut self) {
        let upkeep = self.upkeep();
        if self.crowns > 0 && self.crowns < upkeep {
            self.say(Note::Broke);
        }
        let paid = upkeep.min(self.crowns.max(0));
        self.crowns -= paid;
        self.book(super::annals::Line::Upkeep, paid);
        self.feel_cold();
        self.health_minute();
        self.security_minute();
        self.hope();
        self.ask_for_office();
        self.farm_minute();
        self.maintenance_minute();
        if self.here == 0 { self.paper_minute(); }
        self.at(self.now + 60_000, Event::Minute);
    }

    /// Start a round if material, room and speed are there.
    pub(super) fn begin(&mut self, n: u16) {
        let wanted = self.building(n).is_some_and(|b| b.work.is_none()) && self.building(n).is_some_and(|b| {
            if b.kind == Kind::Digger { self.next_for(b.kind, b.level).is_some() } else { self.wanted(n) }
        });
        let now = self.now;
        if !wanted || !self.building(n).is_some_and(|b| b.on) { return; }
        let Some(r) = self.next_recipe(n) else { return };
        let Some(b) = self.building(n) else { return };
        if b.work.is_some() {
            return;
        }
        if r.takes.iter().enumerate().any(|(i, t)| b.has[i] < t.1) || b.clogged(&r) {
            return;
        }
        let sorts = b.kind == Kind::WasteYard;
        self.planted(n);
        if sorts { self.sort_out(n); }
        let Some(b) = self.building_mut(n) else { return };
        for (i, t) in r.takes.iter().enumerate() {
            b.has[i] -= t.1;
        }
        b.work = Some(Work { left: u64::from(r.ms) * 1000, since: now, rate: 0 });
        let rate = b.rate;
        self.set_rate(n, rate);
        if !r.takes.is_empty() {
            self.wake_around(n);
        }
    }

    /// Settle work at the old speed. A fusion trip requires another pass over the grid.
    pub(super) fn set_rate(&mut self, n: u16, rate: u16) -> bool {
        let now = self.now;
        let Some(b) = self.building(n) else { return false };
        let tripped = b.work.is_some_and(|w| (w.rate > 0) != (rate > 0))
            && self.maintenance_work(n, rate > 0);
        let rate = if tripped { 0 } else { rate };
        let Some(b) = self.building_mut(n) else { return tripped };
        b.rate = rate;
        let Some(w) = &mut b.work else { return tripped };
        if w.rate == rate && rate != 0 {
            return tripped;
        }
        w.left = w.left.saturating_sub((now - w.since) * u64::from(w.rate));
        (w.since, w.rate) = (now, rate);
        let left = w.left;
        b.stamp = b.stamp.wrapping_add(1);
        let stamp = b.stamp;
        if rate > 0 {
            self.at(now + left.div_ceil(u64::from(rate)), Event::Done(n, stamp));
        }
        tripped
    }

    fn finish(&mut self, n: u16, stamp: u32) {
        let Some(b) = self.building(n) else { return };
        if b.stamp != stamp || b.work.is_none() {
            return;
        }
        let refresh = b.kind == Kind::Acre && self.crop_speed(n) != self.season_speed();
        let Some(r) = self.harvest_recipe(n) else { return };
        self.maintenance_work(n, false);
        let Some(b) = self.building_mut(n) else { return };
        b.work = None;
        let kind = b.kind;
        // What a waste yard has no room for goes over the edge.
        let mut kept = [0; 3];
        for (i, t) in r.gives.iter().enumerate() {
            kept[i] = if kind == Kind::WasteYard { t.1.min(holds(kind, t.0).saturating_sub(b.done[i])) } else { t.1 };
            b.done[i] += kept[i];
        }
        for (i, t) in r.gives.iter().enumerate() {
            self.made[t.0 as usize] += u64::from(kept[i]);
            self.tip_over(t.1 - kept[i]);
        }
        if kind == Kind::Paver {
            self.pave(n);
        }
        if kind == Kind::Makerspace {
            self.spark(n);
        }
        if kind.digs() {
            self.dig(n, kind);
        }
        if refresh { self.share_energy(); }
        self.push_out(n);
        self.begin(n);
        if kind.feeds() && self.building(n).is_some_and(|b| b.work.is_none()) {
            self.share_energy();
        }
    }

    /// Offer one piece to a building. Returns whether it was taken.
    pub(super) fn give(&mut self, n: u16, good: Good) -> bool {
        let room = self.room();
        let recipe = self.recipe(n);
        let asked = self.asks(n, good);
        let Some(b) = self.building_mut(n) else { return false };
        if b.kind == Kind::Depot {
            let s = &mut self.stock[good as usize];
            let fits = *s < room;
            *s += i32::from(fits);
            return fits;
        }
        let Some(i) = recipe.as_ref().and_then(|r| r.takes.iter().position(|t| t.0 == good)) else { return false };
        if b.has[i] + b.coming[i] >= asked {
            return false;
        }
        b.has[i] += 1;
        self.supplied(n);
        true
    }

    /// How much of a good it wants to have lying there.
    pub fn asks(&self, n: u16, good: Good) -> u16 {
        if good == Good::Water && self.irrigated(n) { return 0; }
        self.building(n).map_or(0, |b| wants(b.kind, good))
    }
    /// Material has arrived.
    pub(super) fn supplied(&mut self, n: u16) {
        self.begin(n);
        if self.building(n).is_some_and(|b| b.kind.feeds()) {
            self.share_energy();
        }
    }

    pub fn neighbour(x: i32, y: i32, side: u8) -> [i32; 2] {
        let [dx, dy] = AROUND[side as usize % 4];
        [x + dx, y + dy]
    }
}
