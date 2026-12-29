//! Everything the player can do to the world, and why it may be refused.

use super::goods::Good;
use super::island::{index, inside, place, Ground, Top, CABLE, PIECE, PIPE};
use super::kinds::Kind;
use super::research::Topic;
use super::time::Event;
use super::trade::Order;
use super::world::World;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command {
    Build { kind: Kind, x: i32, y: i32, turn: u8 },
    Road { x: i32, y: i32 },
    Belt { x: i32, y: i32, to: u8 },
    Splitter { x: i32, y: i32, to: u8 },
    Pipe { x: i32, y: i32 },
    Cable { x: i32, y: i32 },
    /// A platform on the piece of sky with this field in it.
    Platform { x: i32, y: i32 },
    /// Take away what is here, lines first. Everything is given back.
    Clear { x: i32, y: i32 },
    Switch { building: u16 },
    Upgrade { building: u16 },
    Study(Topic),
    Trade { good: Good, order: Order },
    Rail { x: i32, y: i32 },
    /// A train for the line of this station.
    Train { station: u16, large: bool },
    SellTrain { station: u16 },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    Sky, Taken, Edge, Weight, Crowns, Missing(Good), Unknown, NoLab, Busy, Unhappy, Apart, Nothing, NoTrack, Short, Trains, Rolling,
}

impl Refused {
    pub fn text(self) -> &'static str {
        match self {
            Refused::Sky => "Hier ist kein Boden",
            Refused::Taken => "Hier steht schon etwas",
            Refused::Edge => "Das muss am Inselrand stehen",
            Refused::Weight => "Zu schwer: Die Insel braucht mehr Auftrieb",
            Refused::Crowns => "Zu wenig Kronen",
            Refused::Missing(_) => "Es fehlt",
            Refused::Unknown => "Das muss erst erforscht werden",
            Refused::NoLab => "Dafür brauchst du ein Labor",
            Refused::Busy => "Das geht gerade nicht",
            Refused::Unhappy => "Erst muss das Haus voll und zufrieden sein",
            Refused::Apart => "Plattformen müssen an die Insel anschließen",
            Refused::Nothing => "Hier ist nichts",
            Refused::NoTrack => "Hier liegt kein Gleis",
            Refused::Short => "Das Gleis ist zu kurz für diesen Zug",
            Refused::Trains => "Auf jedem Gleis fährt nur ein Zug",
            Refused::Rolling => "Hier fährt gerade der Zug",
        }
    }
}

const DECK_STEEL: u16 = 4;

impl World {
    pub fn run(&mut self, command: Command) -> Result<(), Refused> {
        match command {
            Command::Build { kind, x, y, turn } => {
                self.can_build(kind, x, y, turn)?;
                self.pay(kind.spec().crowns, kind.spec().goods)?;
                self.found(kind, x, y, turn % 4);
                self.lay_out();
            }
            Command::Road { x, y } => self.lay(x, y, Top::Road, 1, &[], None)?,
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
            Command::Switch { building } => {
                let b = self.building_mut(building).filter(|b| b.kind.spec().workers > 0).ok_or(Refused::Nothing)?;
                b.on = !b.on;
                self.lay_out();
            }
            Command::Upgrade { building } => self.upgrade(building)?,
            Command::Study(topic) => self.start_research(topic)?,
            Command::Trade { good, order } => self.orders[good as usize] = Order { level: order.level.min(5000), ..order },
        }
        Ok(())
    }

    fn free(&self, x: i32, y: i32) -> Result<(), Refused> {
        let f = self.field(x, y);
        if f.ground == Ground::Sky {
            return Err(Refused::Sky);
        }
        if f.building > 0 || f.top != Top::Free {
            return Err(Refused::Taken);
        }
        Ok(())
    }

    /// Whether this may stand here, leaving the price aside.
    pub fn can_build(&self, kind: Kind, x: i32, y: i32, turn: u8) -> Result<(), Refused> {
        if kind == Kind::Heart || kind.spec().needs.is_some_and(|t| !self.knows(t)) {
            return Err(Refused::Unknown);
        }
        let b = super::world::Building::new(kind, x, y, turn % 4);
        for [x, y] in b.fields() {
            self.free(x, y)?;
            if self.field(x, y).above != 0 {
                return Err(Refused::Taken);
            }
        }
        if kind.spec().edge && !self.anywhere && !b.around().any(|([x, y], _)| self.field(x, y).ground == Ground::Sky) {
            return Err(Refused::Edge);
        }
        let (tons, most) = self.weight();
        if tons + kind.spec().tons > most && kind.spec().tons > 0 && !self.anywhere {
            return Err(Refused::Weight);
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
        if f.building > 0 || f.above & line != 0 {
            return Err(Refused::Taken);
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

    pub fn can_lay_platform(&self, x: i32, y: i32) -> Result<(), Refused> {
        let [px, py] = World::piece(x, y);
        // One field stays free around the map, so everything has an edge.
        if px < PIECE || py < PIECE || !inside(px + 2 * PIECE - 1, py + 2 * PIECE - 1) {
            return Err(Refused::Apart);
        }
        let all = (0..PIECE * PIECE).map(|i| [px + i % PIECE, py + i / PIECE]);
        if !all.clone().any(|[x, y]| self.field(x, y).ground == Ground::Sky) {
            return Err(Refused::Taken);
        }
        let near = all.clone().any(|[x, y]| {
            self.field(x, y).ground != Ground::Sky || (0..4).any(|s| { let [a, b] = World::neighbour(x, y, s); self.field(a, b).ground != Ground::Sky })
        });
        if !near {
            return Err(Refused::Apart);
        }
        let (tons, most) = self.weight();
        if tons + PIECE * PIECE / 2 > most { Err(Refused::Weight) } else { Ok(()) }
    }

    fn platform(&mut self, x: i32, y: i32) -> Result<(), Refused> {
        self.can_lay_platform(x, y)?;
        self.pay(20, &[(Good::Steel, DECK_STEEL)])?;
        let [px, py] = World::piece(x, y);
        for i in 0..PIECE * PIECE {
            let f = &mut self.fields[index(px + i % PIECE, py + i / PIECE)];
            if f.ground == Ground::Sky {
                f.ground = Ground::Deck;
            }
        }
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
            self.crowns += 2 * i64::from(f.above.count_ones());
            self.fields[i].above = 0;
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
            (self.fields[i].top, self.fields[i].item) = (Top::Free, None);
        } else if f.building > 0 {
            self.demolish(f.building - 1)?;
        } else {
            return Err(Refused::Nothing);
        }
        self.lay_out();
        Ok(())
    }

    fn demolish(&mut self, n: u16) -> Result<(), Refused> {
        let b = self.building(n).filter(|b| b.kind != Kind::Heart).ok_or(Refused::Nothing)?.clone();
        // The last depot stays, or nothing could ever be moved again.
        if b.kind == Kind::Depot && self.count(Kind::Depot) == 1 {
            return Err(Refused::Busy);
        }
        let s = b.kind.spec();
        self.crowns += s.crowns + if b.level == 2 { 100 } else { 0 };
        let mut back = |good: Good, n: u16| self.stock[good as usize] += i32::from(n);
        for (good, n) in s.goods {
            back(*good, *n);
        }
        if b.level == 2 {
            super::people::UPGRADE.iter().for_each(|t| back(t.0, t.1));
        }
        if let Some(r) = &s.recipe {
            r.takes.iter().zip(b.has).for_each(|(t, n)| back(t.0, n));
            r.gives.iter().zip(b.done).for_each(|(t, n)| back(t.0, n));
        }
        for cart in &b.carts {
            if let Some((good, n)) = cart.load {
                back(good, n);
            }
        }
        // What these carts were bringing will not arrive.
        for cart in b.carts.iter().filter(|c| c.trip == super::carts::Trip::Out) {
            let Some((good, n)) = cart.load else { continue };
            if let Some(o) = self.building_mut(cart.other) {
                if let Some(i) = o.kind.spec().recipe.as_ref().and_then(|r| r.takes.iter().position(|t| t.0 == good)) {
                    o.coming[i] = o.coming[i].saturating_sub(n);
                }
            }
        }
        for f in self.fields.iter_mut().filter(|f| f.building == n + 1) {
            f.building = 0;
        }
        self.buildings[n as usize] = None;
        // Its place may be used again, so its old events must go.
        self.calendar.heap.retain(|e| !matches!(e.0 .2, Event::Done(k, _) | Event::Cart(k, _) | Event::House(k) | Event::Trader(k) if k == n));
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
