//! Everything the player can do to the world, and why it may be refused.

use alloc::vec::Vec;

use super::cards::Card;
use super::earth::Shaping;
use super::goods::Good;
use super::island::{index, inside, place, grid_price, Ground, Top, BURIED, CABLE, HIGH, MEDIUM, PIECE, PIPE, PYLON, STATION};
use super::kinds::Kind;
use super::land::{Lie, BASE, TOP};
use super::links::Span;
use super::lotse::{Mode, Rule, RULES};
use super::memory::Order;
use super::projects::Project;
use super::research::Topic;
use super::ships::{Class, CRESTS, PAINTS};
use super::sites::Site;
use super::space::Mission;
use super::time::Event;
use super::trade;
use super::world::World;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command {
    Telescope { building: u16, action: u8 },
    Crop { building: u16, action: u8 },
    Repair { building: u16, action: u8 },
    Build { kind: Kind, x: i32, y: i32, turn: u8 },
    BuildPlan { plan: u8, x: i32, y: i32, turn: u8 },
    Road { x: i32, y: i32 },
    SteamRoad { x: i32, y: i32 },
    Pylon { x: i32, y: i32 },
    Mast { x: i32, y: i32, voltage: u8 },
    Substation { x: i32, y: i32, voltage: u8 },
    Belt { x: i32, y: i32, to: u8 },
    Splitter { x: i32, y: i32, to: u8 },
    Pipe { x: i32, y: i32 },
    Cable { x: i32, y: i32 },
    /// A platform on the piece of sky with this field in it.
    Platform { x: i32, y: i32 },
    /// Take away what is here, lines first. Worn parts lower the refund.
    Clear { x: i32, y: i32 },
    /// Earthworks on the fields between these two.
    Shape { how: Shaping, from: [i32; 2], to: [i32; 2] },
    /// New land over the sky between these two, so many steps above the shore.
    Reclaim { from: [i32; 2], to: [i32; 2], rise: i8 },
    /// Take new land away again.
    Strip { from: [i32; 2], to: [i32; 2] },
    /// A new bed for the stream.
    Canal { from: [i32; 2], to: [i32; 2] },
    /// Look for water in the area with this field in it.
    Dowse { x: i32, y: i32 },
    /// A beam pump with its left upper field here, and the bed for its water.
    Bore { x: i32, y: i32, to: [i32; 2] },
    /// Call off a job of the excavators.
    DropDig(u8),
    /// A lift, a viaduct or a tunnel.
    Span { span: Span, from: [i32; 2], to: [i32; 2] },
    Switch { building: u16 },
    Upgrade { building: u16 },
    SecondShift { school: u16 },
    Apprentice { home: u16, business: u16 },
    UpgradeDrone { building: u16, slot: u8 },
    UpgradeDigger(u16),
    /// Make a town hall of a town office.
    UpgradeCouncil(u16),
    /// The sweepers clean the quarter around this field first.
    Sweep { x: i32, y: i32 },
    /// What the town office takes care of in the next season.
    Plan(Project),
    /// Do not do this kind of project after all.
    DropPlan(u8),
    /// So much medicine hospitals leave for the houses.
    KeepMedicine(u16),
    /// Put a depot on the tour of a guard post, or take it off.
    Tour { station: u16, depot: u16 },
    /// Send the investigator of a precinct there.
    Investigate { station: u16, trail: super::security::Trail },
    Study(Topic),
    Trade { good: Good, order: trade::Order },
    Rail { x: i32, y: i32 },
    /// A train for the line of this station.
    Train { station: u16, large: bool },
    SellTrain { station: u16 },
    /// Settlers for a new isle.
    Found(Site),
    /// A ship for a line from here to that isle.
    Ship { class: Class, to: u8 },
    Improve { ship: u16 },
    SellShip { ship: u16 },
    /// 1 from the first isle of the line to the second, 2 back, 0 not at all.
    Cargo { ship: u16, good: Good, way: u8 },
    /// Colour and crest of a ship.
    Dress { ship: u16, paint: u8, crest: u8 },
    /// A crane ship takes this building to the other isle of its line.
    Hoist { ship: u16, building: u16 },
    /// It flies over without waiting for anything.
    Send { ship: u16 },
    SetDown { ship: u16, x: i32, y: i32, turn: u8 },
    /// The drones of this tower carry one good to another isle, or work here.
    Relay { building: u16, order: Option<(u8, Good)> },
    /// Give the people of this isle what they ask for.
    Grant,
    /// Choose one of the ideas that are ripe.
    Invent(u8),
    Launch(Mission),
    /// How much a task of LOTSE may do.
    Allow { task: u8, mode: Mode },
    Answer { wish: u8, yes: bool },
    /// Change a rule, add one behind the last or take one away.
    Rule { n: u8, rule: Option<Rule> },
    /// Punch a card for one of the two stacks, behind the last or in place of another.
    Punch { deck: u8, n: u8, card: Card },
    DropCard { deck: u8, n: u8 },
    /// One place forward.
    RaiseCard { deck: u8, n: u8 },
    /// Feed a stack that LOTSE left to a reader, in this order.
    Recall { stack: u8, order: Order },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    Electricians(u8),
    Sky, Taken, Edge, Weight, Crowns, Missing(Good), Unknown, NoLab, Busy, Unhappy, Apart, Nothing, NoTrack, Short, Trains, Rolling,
    Stream, Wet, Soil, Site, NoAir, Heat, NoYard, NoDock, NoIsle, NoPad, NotOrbit, NoCrew,
    FusionRevision, NoCrane, Fixed, TooFar, NoTower, Unseen, Gloomy, Rebuilding,
    NoBench, Parts, PlanName, PlanFull, PlanTaken, PlanUsed,
    NoPuncher, NoReader, DeckFull, Jumbled,
    Steep, Slope, Level,
    NoDigger, NoMiller, NoDredger, Swamped, Held, Even, Sheer, Source, Mouth, Flows,
    Straight, Long, Low, Bare, Basin,
    Searched, Dowser, NoVein,
    Berth, Falls, Native,
    Second, Few, NoOffice, NoLane, NotWinter, Slots,
    Tour, Case,
}

impl Refused {
    pub fn text(self) -> &'static str {
        match self {
            Refused::Electricians(HIGH) => "Für Hochspannung braucht die Insel Orbitalisten",
            Refused::Electricians(MEDIUM) => "Für Mittelspannung braucht die Insel Signaltechniker",
            Refused::Electricians(_) => "Für Niederspannung braucht die Insel Mechaniker",
            Refused::Sky => "Hier ist kein Boden",
            Refused::Taken => "Hier steht schon etwas",
            Refused::Edge => "Das muss am Inselrand stehen",
            Refused::Weight => "Zu schwer: Die Insel braucht mehr Auftrieb",
            Refused::Crowns => "Zu wenig Kronen",
            Refused::Missing(_) => "Es fehlt",
            Refused::Unknown => "Das muss erst erforscht werden",
            Refused::NoLab => "Dafür brauchst du ein Labor",
            Refused::FusionRevision => "Revision auf 100 % erforderlich",
            Refused::Searched => "Hier wurde schon gesucht",
            Refused::Dowser => "Der Rutengänger ist noch unterwegs",
            Refused::NoVein => "Hier ist keine Wasserader bekannt",
            Refused::Busy => "Das geht gerade nicht",
            Refused::Unhappy => "Erst muss das Haus voll und zufrieden sein",
            Refused::Apart => "Das muss an die Insel anschließen",
            Refused::Nothing => "Hier ist nichts",
            Refused::NoTrack => "Hier liegt kein Gleis",
            Refused::Short => "Das Gleis ist zu kurz für diesen Zug",
            Refused::Trains => "Auf jedem Gleis fährt nur ein Zug",
            Refused::Rolling => "Hier fährt gerade der Zug",
            Refused::Stream => "Das muss am Bach stehen",
            Refused::Wet => "Hier fließt der Bach",
            Refused::Soil => "Äcker brauchen gewachsenen Boden",
            Refused::Site => "Das geht nur auf einer bestimmten Insel",
            Refused::NoAir => "Hier oben gibt es keine Luft",
            Refused::Heat => "Zu heiß: Die Station braucht mehr Kühlfächer",
            Refused::NoYard => "Dafür muss auf dieser Insel eine Werft arbeiten",
            Refused::NoDock => "Drüben fehlt ein Lufthafen",
            Refused::NoIsle => "Dafür brauchst du eine zweite Insel",
            Refused::NoPad => "Das startet nur vom Startturm auf dem Startfeld",
            Refused::NotOrbit => "Das startet nur von der Orbitalstation",
            Refused::NoCrew => "Es leben zu wenig Orbitalisten auf den Inseln",
            Refused::NoCrane => "Hier wartet kein freies Kranschiff",
            Refused::Fixed => "Das lässt sich nicht verladen",
            Refused::TooFar => "So weit fliegen Drohnen nicht",
            Refused::NoTower => "Drüben fehlt ein Drohnenturm",
            Refused::Gloomy => "Erst muss die Zufriedenheit 70 erreichen",
            Refused::Rebuilding => "Das Haus wird gerade umgebaut",
            Refused::NoBench => "Dafür muss hier ein Makerspace eingeschaltet sein",
            Refused::Parts => "Wähle eine Maschine und passende Bauteile",
            Refused::PlanName => "Der Bauplan braucht einen Namen",
            Refused::PlanFull => "Das Bauplanbuch ist voll",
            Refused::PlanTaken => "Der Name ist schon vergeben",
            Refused::PlanUsed => "Dieser Bauplan ist in Gebrauch.",
            Refused::NoPuncher => "Dafür muss hier ein Kartenlocher laufen",
            Refused::NoReader => "Dafür muss irgendwo ein Kartenleser laufen",
            Refused::DeckFull => "In diesen Stapel passt keine Karte mehr",
            Refused::Jumbled => "Der Leser stockt: Die Reihenfolge stimmt noch nicht",
            Refused::Unseen => "Niemand kennt diesen Ort",
            Refused::Steep => "Der Boden ist hier zu uneben",
            Refused::Slope => "Das geht nur auf ebenem Boden und auf geraden Rampen",
            Refused::NoDigger => "Dafür brauchst du auf dieser Insel einen Baggerhof",
            Refused::NoMiller => "Hier ist Fels: Dafür brauchst du einen Fräsenschuppen",
            Refused::NoDredger => "Dafür brauchst du auf dieser Insel einen Kanalbagger",
            Refused::Swamped => "Die Bagger haben schon genug zu tun",
            Refused::Held => "Hier trägt der Boden Straßen oder Gebäude",
            Refused::Even => "Hier gibt es nichts zu tun",
            Refused::Sheer => "Die Rampe wird zu steil: höchstens eine Stufe je Feld",
            Refused::Source => "Ein Bachbett beginnt am Wasser",
            Refused::Mouth => "Das Wasser muss bis zum Rand oder in anderes Wasser fließen können",
            Refused::Berth => "Hafen und Werft brauchen hier freien Himmel",
            Refused::Falls => "Hier stürzt der Bach über den Rand",
            Refused::Native => "Abtragen lässt sich nur freies, angeschüttetes Land am Rand",
            Refused::Second => "Auf jeder Insel gibt es nur ein Gemeindebüro",
            Refused::Few => "Ein Gemeindebüro braucht 30 Einwohner auf der Insel",
            Refused::NoOffice => "Dafür brauchst du auf dieser Insel ein Gemeindebüro",
            Refused::NoLane => "Der Spielplatz braucht eine Straße",
            Refused::NotWinter => "Die Wärmestube wird im Herbst für den Winter geplant",
            Refused::Tour => "Eine Runde führt zu höchstens drei Lagern",
            Refused::Case => "Der Ermittler arbeitet an einem anderen Fall",
            Refused::Slots => "Mehr kann die Gemeinde in einer Saison nicht betreuen",
            Refused::Flows => "Das Wasser fände keinen Weg mehr",
            Refused::Straight => "Das geht nur in gerader Linie zwischen zwei Feldern",
            Refused::Long => "So weit reicht das nicht",
            Refused::Low => "Hier ist zu wenig Platz darunter",
            Refused::Bare => "Über dem Tunnel fehlt Fels",
            Refused::Basin => "Daneben ist kein ebener, freier Boden für einen See",
            Refused::Level => "Gleise brauchen vor und nach jeder Rampe ein ebenes Feld",
        }
    }
}

const DECK_STEEL: u16 = 4;
/// Room below nothing but the sky.
pub(super) const OPEN: i32 = 99;

impl World {
    pub fn run(&mut self, command: Command) -> Result<(), Refused> {
        self.obey(command)?;
        self.look_around();
        Ok(())
    }

    fn obey(&mut self, command: Command) -> Result<(), Refused> {
        match command {
            Command::Telescope { building, action } => self.telescope(building, action)?,
            Command::Crop { building, action } => self.crop_action(building, action)?,
            Command::Repair { building, action } => self.repair_action(building, action)?,
            Command::Build { kind, x, y, turn } => {
                self.can_build(kind, x, y, turn)?;
                if kind == Kind::BeamPump {
                    self.has_machine(Kind::Digger)?;
                    if self.digs.len() >= super::earth::JOBS { return Err(Refused::Swamped); }
                }
                self.pay(kind.spec().crowns, kind.spec().goods)?;
                self.found(kind, x, y, turn % 4);
                self.tidy_digs();
                self.lay_out();
            }
            Command::BuildPlan { plan, x, y, turn } => self.build_plan(plan, x, y, turn)?,
            Command::Road { x, y } => self.lay(x, y, Top::Road, 1, &[], None)?,
            Command::SteamRoad { x, y } => {
                let price = self.steam_road_price(x, y)?;
                self.pay(price, &[])?;
                let field = &mut self.fields[index(x, y)];
                field.top = if field.top.rail() { Top::Crossing } else { Top::Road };
                field.above |= PIPE | BURIED;
                self.lay_out();
            }
            Command::Pylon { x, y } => self.place_grid(x, y, HIGH, false)?,
            Command::Mast { x, y, voltage } => self.place_grid(x, y, voltage, false)?,
            Command::Substation { x, y, voltage } => self.place_grid(x, y, voltage, true)?,
            Command::Belt { x, y, to } => self.lay(x, y, Top::Belt(to % 4), 2, &[], Some(Topic::Belts))?,
            Command::Splitter { x, y, to } => self.lay(x, y, Top::Splitter(to % 4), 10, &[], Some(Topic::Belts))?,
            Command::Rail { x, y } => self.lay(x, y, Top::Rail, 3, &[(Good::Steel, 1)], Some(Topic::Rails))?,
            Command::Train { station, large } => self.buy_train(station, large)?,
            Command::SellTrain { station } => self.sell_train(station)?,
            Command::Pipe { x, y } => self.line(x, y, PIPE, None)?,
            Command::Cable { x, y } => {
                let known = self.knows(Topic::Turbines) || self.knows(Topic::Wind);
                self.line(x, y, CABLE, (!known).then_some(Topic::Wind))?;
            }
            Command::Platform { x, y } => self.platform(x, y)?,
            Command::Clear { x, y } => self.clear(x, y)?,
            Command::Shape { how, from, to } => self.shape(how, from, to)?,
            Command::Reclaim { from, to, rise } => self.reclaim(from, to, rise)?,
            Command::Strip { from, to } => self.strip(from, to)?,
            Command::Canal { from, to } => self.canal(from, to)?,
            Command::Dowse { x, y } => self.dowse(x, y)?,
            Command::Bore { x, y, to } => self.bore(x, y, to)?,
            Command::DropDig(n) => self.drop_dig(n)?,
            Command::Span { span, from, to } => self.span(span, from, to)?,
            Command::Trade { good, .. } if !good.traded() => return Err(Refused::Nothing),
            Command::Switch { building } => {
                if self.fusion_locked(building) { return Err(Refused::FusionRevision); }
                let b = self.building_mut(building).filter(|b| b.kind.switched()).ok_or(Refused::Nothing)?;
                b.on = !b.on;
                b.paused = 0;
                self.lay_out();
            }
            Command::SecondShift { school } => self.second_shift(school)?,
            Command::Apprentice { home, business } => self.apprentice(home, business)?,
            Command::UpgradeDrone { building, slot } => self.upgrade_drone(building, slot)?,
            Command::UpgradeDigger(n) => self.upgrade_digger(n)?,
            Command::UpgradeCouncil(n) => self.upgrade_council(n)?,
            Command::Sweep { x, y } => self.prefer(x, y)?,
            Command::Plan(project) => self.plan_project(project)?,
            Command::DropPlan(what) => self.drop_project(what)?,
            Command::KeepMedicine(n) => self.keep_medicine(n)?,
            Command::Tour { station, depot } => self.mark_depot(station, depot)?,
            Command::Investigate { station, trail } => self.investigate(station, trail)?,
            Command::Upgrade { building } => self.upgrade(building)?,
            Command::Study(topic) => self.start_research(topic)?,
            Command::Found(site) => self.found_isle(site)?,
            Command::Ship { class, to } => self.order_ship(class, to)?,
            Command::Improve { ship } => self.improve_ship(ship)?,
            Command::SellShip { ship } => self.sell_ship(ship)?,
            Command::Cargo { ship, good, way } => {
                let s = self.ships.get_mut(ship as usize).and_then(Option::as_mut).ok_or(Refused::Nothing)?;
                s.cargo[good as usize] = way % 3;
            }
            Command::Dress { ship, paint, crest } => {
                let s = self.ships.get_mut(ship as usize).and_then(Option::as_mut).ok_or(Refused::Nothing)?;
                (s.paint, s.crest) = (paint % PAINTS, crest % CRESTS);
            }
            Command::Hoist { ship, building } => self.hoist(ship, building)?,
            Command::Send { ship } => self.send(ship)?,
            Command::SetDown { ship, x, y, turn } => self.set_down(ship, x, y, turn)?,
            Command::Relay { building, order } => self.relay(building, order)?,
            Command::Grant => self.grant()?,
            Command::Invent(idea) => self.invent(idea)?,
            Command::Launch(mission) => self.launch(mission)?,
            Command::Allow { task, mode } => {
                if !self.knows(Topic::Lotse) {
                    return Err(Refused::Unknown);
                }
                *self.lotse.modes.get_mut(task as usize).ok_or(Refused::Nothing)? = mode;
                self.lotse.wishes.retain(|w| w.task != task);
            }
            Command::Answer { wish, yes } => self.answer(wish as usize, yes),
            Command::Rule { n, rule } => {
                if !self.knows(Topic::Lotse) {
                    return Err(Refused::Unknown);
                }
                let n = n as usize;
                match rule {
                    Some(new) if n < self.rules.len() => self.rules[n] = Rule { level: new.level.min(2000), ..new },
                    Some(new) if self.rules.len() < RULES => self.rules.push(new),
                    None if n < self.rules.len() => { self.rules.remove(n); }
                    _ => return Err(Refused::Nothing),
                }
            }
            Command::Punch { deck, n, card } => self.punch(deck, n, card)?,
            Command::DropCard { deck, n } => self.drop_card(deck, n)?,
            Command::RaiseCard { deck, n } => self.raise_card(deck, n)?,
            Command::Recall { stack, order } => self.recall(stack, order)?,
            Command::Trade { good, order } => self.orders[good as usize] = trade::Order { level: order.level.min(5000), ..order },
        }
        Ok(())
    }

    fn free(&self, x: i32, y: i32) -> Result<(), Refused> {
        let f = self.field(x, y);
        if f.ground == Ground::Sky {
            return Err(Refused::Sky);
        }
        if f.building > 0 || f.top != Top::Free || f.above & (PYLON | STATION) != 0 || self.room_below(x, y) == 0 {
            return Err(Refused::Taken);
        }
        Ok(())
    }

    /// Existing roads, crossings and pipes can be reused. Only missing parts cost money.
    pub fn steam_road_price(&self, x: i32, y: i32) -> Result<i64, Refused> {
        if !self.knows(Topic::SteamRoad) { return Err(Refused::Unknown); }
        let f = self.field(x, y);
        if f.ground == Ground::Sky { return Err(Refused::Sky); }
        if f.building != 0 || f.above & (PYLON | STATION | BURIED) != 0 ||
            !matches!(f.top, Top::Free | Top::Road | Top::Rail | Top::Crossing) {
            return Err(Refused::Taken);
        }
        if matches!(self.lie(x, y), Lie::Rough | Lie::Cliff) { return Err(Refused::Slope); }
        if self.room_below(x, y) < 2 { return Err(Refused::Low); }
        Ok(i64::from(!f.top.road()) + 2 * i64::from(f.above & PIPE == 0))
    }

    pub fn qualified(&self, voltage: u8) -> bool {
        let level = match voltage {
            0 => 2,
            MEDIUM => 3,
            HIGH => 4,
            _ => return false,
        };
        self.all().any(|(_, b)| b.kind == Kind::House && b.people > 0 && b.level >= level)
    }

    pub fn grid_cost(&self, x: i32, y: i32, voltage: u8, station: bool) -> Result<i64, Refused> {
        let topic = match voltage {
            0 if !station => Topic::LowVoltage,
            MEDIUM => Topic::MediumVoltage,
            HIGH => Topic::HighVoltage,
            _ => return Err(Refused::Unknown),
        };
        if !self.knows(topic) { return Err(Refused::Unknown); }
        if !self.qualified(voltage) { return Err(Refused::Electricians(voltage)); }
        self.free(x, y)?;
        let f = self.field(x, y);
        if f.ground == Ground::Water { return Err(Refused::Wet); }
        if matches!(self.lie(x, y), Lie::Rough | Lie::Cliff) { return Err(Refused::Slope); }
        if self.room_below(x, y) < OPEN { return Err(Refused::Low); }
        let reuse = f.above == CABLE && voltage == 0;
        if f.above != 0 && !reuse { return Err(Refused::Taken); }
        Ok(grid_price(voltage | if station { STATION } else { PYLON }) - if reuse { 2 } else { 0 })
    }

    fn place_grid(&mut self, x: i32, y: i32, voltage: u8, station: bool) -> Result<(), Refused> {
        self.pay(self.grid_cost(x, y, voltage, station)?, &[])?;
        self.fields[index(x, y)].above = CABLE | voltage | if station { STATION } else { PYLON };
        self.lay_out();
        Ok(())
    }

    /// Whether this may stand here, leaving the price aside.
    pub fn can_build(&self, kind: Kind, x: i32, y: i32, turn: u8) -> Result<(), Refused> {
        self.can_place(kind, x, y, turn, self.burden(kind))
    }

    pub(super) fn can_place(&self, kind: Kind, x: i32, y: i32, turn: u8, more: i32) -> Result<(), Refused> {
        if kind == Kind::Heart || kind.spec().needs.is_some_and(|t| !self.knows(t)) {
            return Err(Refused::Unknown);
        }
        if self.site == Site::Orbit && kind.earthly() {
            return Err(Refused::NoAir);
        }
        if kind.spec().only.is_some_and(|s| s != self.site) && !self.anywhere {
            return Err(Refused::Site);
        }
        if kind == Kind::Council { self.council_needs()?; }
        let b = super::world::Building::new(kind, x, y, turn % 4);
        for [x, y] in b.fields() {
            self.free(x, y)?;
            match self.field(x, y).ground {
                Ground::Water => return Err(Refused::Wet),
                Ground::Deck if kind == Kind::Acre => return Err(Refused::Soil),
                _ => {}
            }
            if self.field(x, y).above != 0 || self.room_below(x, y) < OPEN {
                return Err(Refused::Taken);
            }
        }
        self.floor_for(kind, b.fields())?;
        if kind.spec().edge && !self.anywhere && !b.around().any(|([x, y], _)| self.field(x, y).ground == Ground::Sky) {
            return Err(Refused::Edge);
        }
        if kind.spec().stream && !b.around().any(|([x, y], _)| self.field(x, y).ground == Ground::Water) {
            return Err(Refused::Stream);
        }
        if kind == Kind::BeamPump && !self.anywhere && !self.vein_at(x + 1, y + 1).is_some_and(|v| v.found) {
            return Err(Refused::NoVein);
        }
        if kind == Kind::Weir && self.basin(&b).is_empty() {
            return Err(Refused::Basin);
        }
        let (tons, most) = (self.weight().0, self.may_carry(kind));
        if tons + more > most && more > 0 && !self.anywhere {
            return Err(if self.site == Site::Orbit { Refused::Heat } else { Refused::Weight });
        }
        Ok(())
    }

    fn lay(&mut self, x: i32, y: i32, top: Top, crowns: i64, goods: &[(Good, u16)], needs: Option<Topic>) -> Result<(), Refused> {
        if needs.is_some_and(|t| !self.knows(t)) {
            return Err(Refused::Unknown);
        }
        let old = self.field(x, y).top;
        // A belt may be turned by laying it again.
        let turns = matches!((old, top), (Top::Belt(_), Top::Belt(_))) && old != top;
        // Roads and track may cross.
        let crosses = matches!((old, top), (Top::Road, Top::Rail) | (Top::Rail, Top::Road));
        if !turns && !crosses {
            self.free(x, y)?;
        }
        if matches!(self.lie(x, y), Lie::Rough | Lie::Cliff) {
            return Err(Refused::Slope);
        }
        if self.room_below(x, y) < if top == Top::Rail { 3 } else { 2 } {
            return Err(Refused::Low);
        }
        if top == Top::Rail && !self.gentle(x, y) {
            return Err(Refused::Level);
        }
        if top == Top::Rail && self.joins_trains(x, y) {
            return Err(Refused::Trains);
        }
        if !turns {
            self.pay(crowns, goods)?;
        }
        let top = if crosses { Top::Crossing } else { top };
        self.fields[index(x, y)].top = top;
        if self.fields[index(x, y)].item.is_some() {
            self.at(self.now, Event::Belt(index(x, y) as u16));
        }
        self.lay_out();
        self.rouse(x, y);
        Ok(())
    }

    /// Belts around a changed field may have a new way.
    fn rouse(&mut self, x: i32, y: i32) {
        for side in 0..4 {
            let [nx, ny] = World::neighbour(x, y, side);
            if self.field(nx, ny).item.is_some_and(|t| t.stuck) {
                self.at(self.now, Event::Belt(index(nx, ny) as u16));
            }
        }
    }

    fn line(&mut self, x: i32, y: i32, line: u8, needs: Option<Topic>) -> Result<(), Refused> {
        if needs.is_some() {
            return Err(Refused::Unknown);
        }
        let f = self.field(x, y);
        if f.ground == Ground::Sky {
            return Err(Refused::Sky);
        }
        if f.building > 0 || f.above & (line | PYLON | STATION) != 0 {
            return Err(Refused::Taken);
        }
        if self.room_below(x, y) < 3 {
            return Err(Refused::Low);
        }
        self.pay(2, &[])?;
        self.fields[index(x, y)].above |= line;
        self.lay_out();
        Ok(())
    }

    /// The left upper field of the piece this field is in.
    pub fn piece(x: i32, y: i32) -> [i32; 2] {
        [x.div_euclid(PIECE) * PIECE, y.div_euclid(PIECE) * PIECE]
    }

    /// The height a platform would get: that of most ground around it. Where
    /// there is no sky it stands on posts, as high as the highest rock below.
    pub fn deck_level(&self, x: i32, y: i32) -> u8 {
        let [px, py] = World::piece(x, y);
        let mut votes = [0u8; TOP as usize + 1];
        let mut most = 0;
        for [x, y] in (0..PIECE * PIECE).map(|i| [px + i % PIECE, py + i / PIECE]) {
            if self.field(x, y).ground != Ground::Sky {
                most = most.max(self.corners(x, y).into_iter().max().unwrap_or(0));
                continue;
            }
            for side in 0..4 {
                let [a, b] = World::neighbour(x, y, side);
                if self.field(a, b).ground != Ground::Sky {
                    let [p, q] = self.rim(a, b, side + 2);
                    votes[p.min(TOP) as usize] += 1 + u8::from(p == q) * 2;
                    votes[q.min(TOP) as usize] += 1;
                }
            }
        }
        if self.over_rock(px, py) {
            return most;
        }
        (0..=TOP).rev().max_by_key(|l| votes[*l as usize]).unwrap_or(BASE)
    }
    /// Whether a platform on this piece would only cover slopes.
    fn over_rock(&self, px: i32, py: i32) -> bool {
        let all = || (0..PIECE * PIECE).map(|i| [px + i % PIECE, py + i / PIECE]);
        all().all(|[x, y]| self.field(x, y).ground != Ground::Sky) && all().any(|[x, y]| self.slopes(x, y))
    }
    /// Free rock that is not level.
    fn slopes(&self, x: i32, y: i32) -> bool {
        self.field(x, y).ground == Ground::Rock && self.free(x, y).is_ok() && self.field(x, y).above == 0 && self.lie(x, y) != Lie::Flat
    }

    pub fn can_lay_platform(&self, x: i32, y: i32) -> Result<(), Refused> {
        let [px, py] = World::piece(x, y);
        // One field stays free around the map, so everything has an edge.
        if px < PIECE || py < PIECE || !inside(px + 2 * PIECE - 1, py + 2 * PIECE - 1) {
            return Err(Refused::Apart);
        }
        let all = (0..PIECE * PIECE).map(|i| [px + i % PIECE, py + i / PIECE]);
        if !all.clone().any(|[x, y]| self.field(x, y).ground == Ground::Sky) && !self.over_rock(px, py) {
            return Err(Refused::Taken);
        }
        let near = all.clone().any(|[x, y]| {
            self.field(x, y).ground != Ground::Sky || (0..4).any(|s| { let [a, b] = World::neighbour(x, y, s); self.field(a, b).ground != Ground::Sky })
        });
        if !near {
            return Err(Refused::Apart);
        }
        if all.clone().any(|[x, y]| self.room_below(x, y) < OPEN) {
            return Err(Refused::Taken);
        }
        self.leaves_open(&all.collect::<Vec<_>>())?;
        // Room for the fire that is missing must not wait for that fire.
        let (tons, most) = (self.weight().0, self.may_carry(Kind::Boiler));
        if self.site != Site::Orbit && tons + PIECE * PIECE / 2 > most { Err(Refused::Weight) } else { Ok(()) }
    }

    fn platform(&mut self, x: i32, y: i32) -> Result<(), Refused> {
        self.can_lay_platform(x, y)?;
        self.pay(20, &[(Good::Steel, DECK_STEEL)])?;
        let [px, py] = World::piece(x, y);
        let (level, posts) = (self.deck_level(x, y), self.over_rock(px, py));
        // Look at all of them before the first one changes.
        let slopes: Vec<usize> = (0..PIECE * PIECE).map(|i| [px + i % PIECE, py + i / PIECE]).filter(|[x, y]| posts && self.slopes(*x, *y)).map(|[x, y]| index(x, y)).collect();
        for i in slopes {
            let f = &mut self.fields[i];
            (f.ground, f.level, f.posts) = (Ground::Deck, level, true);
        }
        for i in 0..PIECE * PIECE {
            let f = &mut self.fields[index(px + i % PIECE, py + i / PIECE)];
            if f.ground == Ground::Sky {
                (f.ground, f.level) = (Ground::Deck, level);
            }
        }
        self.tidy_digs();
        self.lay_out();
        Ok(())
    }

    fn clear(&mut self, x: i32, y: i32) -> Result<(), Refused> {
        if !inside(x, y) {
            return Err(Refused::Nothing);
        }
        let f = self.field(x, y);
        let i = index(x, y);
        if f.above != 0 {
            self.crowns += self.line_return(x, y);
            self.fields[i].above = 0;
        } else if self.cut_link(i) {
            // The road at its end stays.
        } else if f.top.rail() {
            if self.under_train(i) {
                return Err(Refused::Rolling);
            }
            self.crowns += 3;
            self.stock[Good::Steel as usize] += 1;
            self.fields[i].top = if f.top == Top::Crossing { Top::Road } else { Top::Free };
        } else if f.top != Top::Free {
            self.crowns += match f.top { Top::Road => 1, Top::Belt(_) => 2, _ => 10 };
            if let Some(item) = f.item {
                self.stock[item.good as usize] += 1;
            }
            (self.fields[i].top, self.fields[i].item, self.fields[i].paved) = (Top::Free, None, false);
        } else if f.building > 0 {
            self.demolish(f.building - 1)?;
        } else if f.ground == Ground::Water {
            self.close_bed(i)?;
        } else if !self.cut_span(i) {
            return Err(Refused::Nothing);
        }
        self.tidy_digs();
        self.lay_out();
        Ok(())
    }

    /// All fields that a click with the clearing tool would touch.
    pub fn covered(&self, x: i32, y: i32) -> ([i32; 2], [i32; 2]) {
        let f = self.field(x, y);
        match f.building.checked_sub(1).and_then(|n| self.building(n)) {
            Some(b) if f.above == 0 => ([b.x, b.y], b.size()),
            _ => (if inside(x, y) { place(index(x, y)) } else { [x, y] }, [1, 1]),
        }
    }
}
