//! Trains: a steam engine burns coal, makes steam from water and pulls what
//! is coupled to it. Every vehicle rolls on two bogies along the rails, so it
//! turns in curves and climbs slopes with the track.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use super::craft::Refusal;
use super::guard;
use super::layer::{self, Halt};
use super::overhead::{self, Overhead};
use super::rail::{self, Spot, AHEAD};
use super::{step, Cell};
use crate::block::{self, is_engine, COACH, EXPRESS, GANTRY, HOPPER, LAYER, LOCO, RAIL, SALOON};
use crate::math::*;
use crate::world::World;

/// Vehicles of all trains together, enough for one message to a guest.
pub const MOST: usize = 96;
/// Pieces of coal in the bunker of an engine, goods in a wagon.
pub const BUNKER: u16 = 32;
pub const LOAD: u16 = 256;
/// Rails on a track wagon, and how many the hand moves at once.
pub const STOCK: u16 = 1024;
const ARMFUL: u16 = 128;
/// What one use of the hand moves.
const SHOVEL: u16 = 32;
/// Seconds one piece of coal burns.
const PIECE: f32 = 40.0;
const TOP_SPEED: f32 = 12.0;
/// An electric train without other vehicles, and with them.
pub const EXPRESS_SPEED: f32 = 44.0;
/// Kilowatts a power car takes at most, and its share of that at rest.
pub const RATED: f32 = 240.0;
const AT_REST: f32 = 0.2;
/// Force of a steam engine and of a power car.
const PULL: f32 = 30.0;
const EXPRESS_PULL: f32 = 20.0;
/// Steps between two looks of the guard, who also rules a slow train.
const GUARD: u32 = 8;
const FAST: f32 = 0.5;
/// Speed the narrow curves allow.
const CURVE: f32 = 7.0;
/// Room between two vehicles, and radius of the wheels.
const COUPLING: f32 = 0.16;
pub const WHEEL: f32 = 0.27;

/// Half the way between the bogies, and what stands out behind each.
pub fn size(kind: block::Id) -> (f32, f32) {
    match kind {
        LOCO => (0.85, 0.6),
        EXPRESS | SALOON => (1.15, 0.7),
        COACH | LAYER => (0.7, 0.45),
        _ => (0.58, 0.4),
    }
}

/// Places for people, feet on the frame: to the right, up and back.
fn seats(kind: block::Id) -> &'static [V3] {
    match kind {
        LOCO => &[[0.17, 0.02, 0.86], [-0.17, 0.02, 0.86]],
        COACH => &[[0.18, 0.02, -0.4], [-0.18, 0.02, -0.4], [0.18, 0.02, 0.45], [-0.18, 0.02, 0.45]],
        EXPRESS => &[[0.0, 0.02, -0.72], [0.18, 0.02, 0.3], [-0.18, 0.02, 0.3], [0.18, 0.02, 1.0], [-0.18, 0.02, 1.0]],
        SALOON => &[[0.18, 0.02, -1.0], [-0.18, 0.02, -1.0], [0.18, 0.02, -0.2], [-0.18, 0.02, -0.2], [0.18, 0.02, 0.6], [-0.18, 0.02, 0.6]],
        _ => &[],
    }
}

#[derive(Clone)]
pub struct Car {
    pub id: u32,
    pub kind: block::Id,
    /// The bogies, the first is nearer to the head of the train.
    pub front: Spot,
    pub rear: Spot,
    /// It looks to the tail of the train.
    pub turned: bool,
    pub coal: u16,
    /// Seconds the piece in the fire still burns.
    pub fire: f32,
    pub water: f32,
    /// A power car has the share of its power here that the wire gives.
    pub steam: f32,
    pub load: (block::Id, u16),
    riders: Vec<(u32, V3)>,
    /// What the driver wants: ahead, and which way at switches.
    wish: [f32; 2],
    whistle: f32,
    roll: f32,
}

#[derive(Clone, Default)]
pub struct Train {
    pub cars: Vec<Car>,
    /// Towards the head.
    pub speed: f32,
    /// The most the guard of a fast train allows.
    limit: f32,
    hurt: f32,
    /// It lays rails, the driver knows why it does not, and the last curve
    /// was asked for with the wish that still holds.
    lays: bool,
    told: bool,
    bent: bool,
}

/// A vehicle as everybody sees it, also guests.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub id: u32,
    pub kind: block::Id,
    pub pos: V3,
    pub turn: Turn,
    /// The way it looks counts as ahead.
    pub speed: f32,
    /// Angle of the wheels.
    pub roll: f32,
    pub coal: u8,
    pub water: f32,
    pub steam: f32,
    pub burns: bool,
    pub whistles: bool,
    /// The driver gives steam.
    pub works: bool,
    pub load: (block::Id, u16),
}

/// What using a vehicle did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Use {
    Nothing,
    Boarded,
    /// Goods go from the hand to the vehicle.
    Taken(block::Id, u16),
    /// And the other way.
    Given(block::Id, u16),
}

/// Calls of the driver.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Call {
    Whistle = 0,
    Uncouple = 1,
}

impl Call {
    pub fn from_u8(n: u8) -> Option<Self> {
        [Self::Whistle, Self::Uncouple].get(n as usize).copied()
    }
}

#[derive(Default)]
pub struct Rails {
    pub trains: Vec<Train>,
    pub seen: Vec<Seen>,
    /// Bumps of this step, for dust and noise.
    pub bumps: Vec<V3>,
    /// Where rails were laid in this step.
    pub laid: Vec<V3>,
    /// Drivers to be told why no more are.
    pub halts: Vec<(u32, Halt)>,
    /// The wires over the tracks.
    pub wire: Overhead,
    beat: u32,
}

impl Car {
    pub fn new(id: u32, kind: block::Id, front: Spot, rear: Spot) -> Self {
        Self { id, kind, front, rear, turned: false, coal: 0, fire: 0.0, water: 1.0, steam: 0.0, load: (block::AIR, 0), riders: Vec::new(), wish: [0.0; 2], whistle: 0.0, roll: 0.0 }
    }

    fn sign(&self) -> f32 {
        if self.turned { -1.0 } else { 1.0 }
    }

    fn mass(&self) -> f32 {
        match self.kind {
            LOCO => 4.0,
            EXPRESS => 3.0,
            SALOON => 1.4,
            LAYER => 1.0 + self.load.1 as f32 / STOCK as f32,
            _ => 1.0 + self.load.1 as f32 / LOAD as f32,
        }
    }

    /// Middle and direction of the vehicle.
    fn stands(&self) -> (V3, Turn) {
        let (head, tail) = if self.turned { (self.rear, self.front) } else { (self.front, self.rear) };
        let (head, tail) = (head.point(), tail.point());
        let back = normalize(sub(tail, head));
        let right = normalize(cross([0.0, 1.0, 0.0], back));
        (scale(add(head, tail), 0.5), Turn([right, cross(back, right), back]))
    }

    fn moved(&self, world: &World, way: f32) -> Option<(Spot, Spot)> {
        Some((self.front.go(world, way)?, self.rear.go(world, way)?))
    }

    fn see(&self, speed: f32) -> Seen {
        let (pos, turn) = self.stands();
        Seen {
            id: self.id,
            kind: self.kind,
            pos,
            turn,
            speed: speed * self.sign(),
            roll: self.roll,
            coal: self.coal.min(255) as u8,
            water: self.water,
            steam: self.steam,
            burns: self.fire > 0.0,
            whistles: self.whistle > 0.0,
            works: self.steam > 0.02 && self.wish[0] != 0.0,
            load: self.load,
        }
    }

    /// Everything somebody gets who takes it apart.
    fn goods(&self) -> Vec<(block::Id, u16)> {
        let mut out = alloc::vec![(self.kind, 1)];
        out.extend((self.coal > 0).then_some((block::COAL_ORE, self.coal)));
        out.extend((self.load.1 > 0).then_some(self.load));
        out
    }
}

impl Seen {
    /// Present place of a point of the vehicle.
    pub fn point(&self, p: V3) -> V3 {
        add(self.pos, self.turn.apply(p))
    }

    pub fn yaw(&self) -> f32 {
        let back = self.turn.0[2];
        atan2(-back[0], back[2])
    }
}

impl Train {
    fn turn_round(&mut self) {
        self.cars.reverse();
        for car in &mut self.cars {
            (car.front, car.rear) = (car.rear.back(), car.front.back());
            car.turned = !car.turned;
        }
        self.speed = -self.speed;
    }

    /// What the driver of a power car wants, towards the head.
    fn lead(&self) -> Option<f32> {
        self.cars.iter().find(|c| c.kind == EXPRESS && !c.riders.is_empty() && c.wish[0] != 0.0).map(|c| c.wish[0] * c.sign())
    }

    /// Cells below the whole train.
    fn cells(&self, world: &World, out: &mut BTreeSet<Cell>) {
        for car in &self.cars {
            let (half, over) = size(car.kind);
            let ways = [-over, 0.0, half * 0.5, half, half * 1.5, half * 2.0, half * 2.0 + over];
            out.extend(ways.iter().filter_map(|w| car.rear.go(world, *w)).map(|s| s.cell));
        }
    }

    fn mass(&self) -> f32 {
        self.cars.iter().map(Car::mass).sum()
    }

    /// The outermost bogie on one side, looking outwards.
    fn end(&self, head: bool) -> (Spot, block::Id) {
        if head {
            let car = &self.cars[0];
            (car.front, car.kind)
        } else {
            let car = &self.cars[self.cars.len() - 1];
            (car.rear.back(), car.kind)
        }
    }
}

fn gap(a: block::Id, b: block::Id) -> f32 {
    size(a).1 + size(b).1 + COUPLING
}

impl Rails {
    pub fn cells(&self, world: &World) -> BTreeSet<Cell> {
        let mut out = BTreeSet::new();
        self.trains.iter().for_each(|t| t.cells(world, &mut out));
        out
    }

    fn count(&self) -> usize {
        self.trains.iter().map(|t| t.cars.len()).sum()
    }

    /// Put a vehicle on the rail in `at`. Next to a train it is coupled on.
    pub fn place(&mut self, world: &World, id: u32, kind: block::Id, at: Cell, look: V3) -> Result<(), Refusal> {
        let middle = Spot::middle(world, at, look).filter(|_| self.count() < MOST).ok_or(Refusal::NoRails)?;
        let (half, _) = size(kind);
        let here = middle.point();
        for train in &mut self.trains {
            for head in [true, false] {
                let (end, other) = train.end(head);
                let near = end.go(world, gap(kind, other));
                let Some((near, far)) = near.and_then(|n| Some((n, n.go(world, half * 2.0)?))) else { continue };
                if length(sub(scale(add(near.point(), far.point()), 0.5), here)) > 1.6 {
                    continue;
                }
                // Not into the train at the other side of a ring.
                let mut own = BTreeSet::new();
                train.cells(world, &mut own);
                if own.contains(&far.cell) {
                    continue;
                }
                let mut car = Car::new(id, kind, far, near.back().back());
                if !head {
                    (car.front, car.rear) = (near.back(), far.back());
                }
                car.turned = dot(car.front.ahead(), look) < 0.0;
                if head { train.cars.insert(0, car) } else { train.cars.push(car) }
                return Ok(());
            }
        }
        // On a short track it moves away from the end.
        let spots = [0.0, 0.3, -0.3, 0.6, -0.6].into_iter().find_map(|off| {
            Some((middle.go(world, off + half)?, middle.go(world, off - half)?))
        });
        let (front, rear) = spots.ok_or(Refusal::NoRails)?;
        let train = Train { cars: alloc::vec![Car::new(id, kind, front, rear)], ..Train::default() };
        let mut cells = BTreeSet::new();
        train.cells(world, &mut cells);
        if cells.iter().any(|c| self.cells(world).contains(c)) {
            return Err(Refusal::NoRails);
        }
        self.trains.push(train);
        Ok(())
    }

    /// The train that waits at the first station of a new world.
    pub fn at_the_station(world: &World) -> Vec<Train> {
        let mut all = Self::default();
        let Some([x, y, z]) = world.lines.home() else { return all.trains };
        let east = [1.0, 0.0, 0.0];
        let mut back = 0;
        for (id, kind) in [(1, LOCO), (2, HOPPER), (3, COACH), (4, COACH)] {
            // The first place where it is coupled to the others.
            for _ in 0..5 {
                let before = all.trains.clone();
                let there = all.place(world, id, kind, [x + 8 - back, y, z], east);
                if there.is_ok() && all.trains.len() == 1 {
                    break;
                }
                all.trains = before;
                back += 1;
            }
        }
        for car in all.trains.iter_mut().flat_map(|t| &mut t.cars) {
            match car.kind {
                LOCO => (car.coal, car.water) = (BUNKER, 1.0),
                HOPPER => car.load = (block::COAL_ORE, 96),
                _ => {}
            }
        }
        all.trains
    }

    fn car(&mut self, id: u32) -> Option<&mut Car> {
        self.trains.iter_mut().flat_map(|t| &mut t.cars).find(|c| c.id == id)
    }

    /// An engine nobody has looked after for years.
    pub fn drain(&mut self, id: u32) {
        if let Some(car) = self.car(id) {
            (car.water, car.coal) = (0.0, 0);
        }
    }

    /// Whether a goods wagon catches something that falls into it.
    pub fn catch(&mut self, at: V3, id: block::Id) -> bool {
        let over = |s: &&Seen| s.kind == HOPPER && {
            let way = sub(at, s.pos);
            way[0] * way[0] + way[2] * way[2] < 1.1 && (0.0..2.2).contains(&way[1])
        };
        let Some(id_of) = self.seen.iter().find(over).map(|s| s.id) else { return false };
        let Some(car) = self.car(id_of).filter(|c| c.load.1 < LOAD && (c.load.1 == 0 || c.load.0 == id)) else { return false };
        car.load = (id, car.load.1 + 1);
        true
    }

    /// Goods wagons that stand beside a running belt: what the next piece is,
    /// and where on the belt it lands.
    pub fn tip(&self, world: &World) -> Vec<(block::Id, V3)> {
        let stands = |s: &&Seen| s.kind == HOPPER && s.load.1 > 0 && s.speed.abs() < 0.05;
        let beside = |s: &Seen| {
            let [x, y, z] = cell(add(s.pos, [0.0, 0.2, 0.0]));
            let around = (-1..=1).flat_map(|a| (-1..=1).flat_map(move |b| [0, -1].map(|h| [x + a, y + h, z + b])));
            around.filter(|c| world.running.contains_key(c) && block::item(world.get_block(c[0], c[1], c[2])) == block::BELT).min_by_key(|c| (c[0] - x).abs() + (c[2] - z).abs())
        };
        self.seen.iter().filter(stands).filter_map(|s| beside(s).map(|c| (s.load.0, [c[0] as f32 + 0.5, c[1] as f32 + 1.2, c[2] as f32 + 0.5]))).collect()
    }

    /// A piece has left the wagon next to this place.
    pub fn tipped(&mut self, at: V3) {
        let gap = |s: &Seen| length(sub(s.pos, at));
        let from = self.seen.iter().filter(|s| s.kind == HOPPER && s.load.1 > 0 && s.speed.abs() < 0.05).min_by(|a, b| gap(a).total_cmp(&gap(b))).map(|s| s.id);
        if let Some(car) = from.and_then(|id| self.car(id)) {
            car.load.1 -= 1;
        }
    }

    /// Use a vehicle with something in the hand, of which there are `count`.
    pub fn handle(&mut self, person: u32, id: u32, with: block::Id, count: u16) -> Use {
        let aboard = self.riding(person).is_some();
        let Some(car) = self.car(id) else { return Use::Nothing };
        if car.kind == LOCO && with == block::COAL_ORE && count > 0 {
            let n = count.min(SHOVEL / 4).min(BUNKER - car.coal.min(BUNKER));
            if n > 0 {
                car.coal += n;
                return Use::Taken(with, n);
            }
        }
        if car.kind == HOPPER {
            let fits = block::is_collectible(with) && !block::is_vehicle(with) && count > 0;
            let n = count.min(SHOVEL).min(LOAD - car.load.1);
            if fits && n > 0 && (car.load.1 == 0 || car.load.0 == with) {
                car.load = (with, car.load.1 + n);
                return Use::Taken(with, n);
            }
            let n = car.load.1.min(SHOVEL);
            car.load.1 -= n;
            return if n > 0 { Use::Given(car.load.0, n) } else { Use::Nothing };
        }
        if car.kind == LAYER {
            let n = count.min(ARMFUL).min(STOCK - car.load.1);
            // It carries rails, or masts for the wire.
            if matches!(with, RAIL | GANTRY) && n > 0 && (car.load.1 == 0 || car.load.0 == with) {
                car.load = (with, car.load.1 + n);
                return Use::Taken(with, n);
            }
            let n = if with == car.load.0 { 0 } else { car.load.1.min(ARMFUL) };
            car.load.1 -= n;
            return if n > 0 { Use::Given(car.load.0, n) } else { Use::Nothing };
        }
        let free = seats(car.kind).iter().find(|s| car.riders.iter().all(|r| r.1 != **s));
        match free.filter(|_| !aboard) {
            Some(seat) => {
                car.riders.push((person, *seat));
                Use::Boarded
            }
            None => Use::Nothing,
        }
    }

    /// Take a vehicle off the rails. Nobody may sit in it, and it has to stand.
    pub fn take(&mut self, id: u32) -> Option<Vec<(block::Id, u16)>> {
        let at = self.trains.iter().position(|t| t.speed.abs() < 0.5 && t.cars.iter().any(|c| c.id == id && c.riders.is_empty()))?;
        let mut train = self.trains.swap_remove(at);
        let place = train.cars.iter().position(|c| c.id == id)?;
        let tail = train.cars.split_off(place + 1);
        let goods = train.cars.pop()?.goods();
        for cars in [train.cars, tail] {
            if !cars.is_empty() {
                self.trains.push(Train { cars, ..Train::default() });
            }
        }
        Some(goods)
    }

    pub fn leave(&mut self, person: u32) {
        for car in self.trains.iter_mut().flat_map(|t| &mut t.cars) {
            if car.riders.first().is_some_and(|r| r.0 == person) {
                car.wish = [0.0; 2];
            }
            car.riders.retain(|r| r.0 != person);
        }
    }

    /// Vehicle and seat of somebody.
    pub fn riding(&self, person: u32) -> Option<(u32, V3)> {
        self.trains.iter().flat_map(|t| &t.cars).find_map(|c| {
            c.riders.iter().find(|r| r.0 == person).map(|r| (c.id, r.1))
        })
    }

    fn driven(&mut self, person: u32) -> Option<&mut Car> {
        self.trains.iter_mut().flat_map(|t| &mut t.cars).find(|c| is_engine(c.kind) && c.riders.first().is_some_and(|r| r.0 == person))
    }

    pub fn steer(&mut self, person: u32, wish: [f32; 2]) {
        if let Some(car) = self.driven(person) {
            car.wish = wish;
        }
    }

    pub fn call(&mut self, person: u32, call: Call) {
        let Some(car) = self.driven(person) else { return };
        if call == Call::Whistle {
            car.whistle = 0.9;
            return;
        }
        // Behind the engine, seen from its driver.
        let id = car.id;
        for t in 0..self.trains.len() {
            let train = &mut self.trains[t];
            let Some(at) = train.cars.iter().position(|c| c.id == id) else { continue };
            let cut = if train.cars[at].turned { at } else { at + 1 };
            if cut == 0 || cut == train.cars.len() {
                return;
            }
            let (cars, speed) = (train.cars.split_off(cut), train.speed);
            let place = cars[0].front.point();
            self.trains.push(Train { cars, speed, ..Train::default() });
            self.bumps.push(place);
            return;
        }
    }

    /// The vehicle somebody looks at, and how far it is.
    pub fn in_view(&self, eye: V3, ray: V3, reach: f32) -> Option<(u32, f32)> {
        (1..=(reach * 8.0) as i32).find_map(|i| {
            let far = i as f32 / 8.0;
            let p = add(eye, scale(ray, far));
            let hit = self.seen.iter().find(|s| {
                let d = sub(p, s.pos);
                let [x, y, z] = s.turn.0.map(|axis| dot(d, axis));
                let (half, over) = size(s.kind);
                let high = if s.kind == HOPPER { 1.0 } else { 1.9 };
                x.abs() < 0.48 && (0.05..high).contains(&y) && z.abs() < half + over
            })?;
            Some((hit.id, far))
        })
    }

    /// Whoever stands before a moving train: its foremost point and speed.
    pub fn dangers(&mut self) -> Vec<(V3, V3)> {
        let mut out = Vec::new();
        for t in &mut self.trains {
            if t.hurt <= 0.0 && t.speed.abs() > 3.0 {
                let (end, kind) = t.end(t.speed > 0.0);
                let ahead = end.ahead();
                out.push((add(end.point(), scale(ahead, size(kind).1)), scale(ahead, t.speed.abs())));
            }
        }
        out
    }

    /// Somebody was hit there. The next blow comes a while later.
    pub fn struck(&mut self, at: V3) {
        for t in &mut self.trains {
            if length(sub(t.end(t.speed > 0.0).0.point(), at)) < 1.5 {
                t.hurt = 0.7;
            }
        }
    }

    /// Move all trains. Returns what fell off the rails and where.
    pub fn step(&mut self, world: &mut World, here: impl Fn(u32) -> bool, dt: f32) -> Vec<(V3, Vec<(block::Id, u16)>)> {
        self.bumps.clear();
        self.laid.clear();
        self.halts.clear();
        self.beat += 1;
        let look = self.beat % 32 == 0;
        for t in &mut self.trains {
            t.hurt -= dt;
            for car in &mut t.cars {
                if car.riders.iter().any(|r| !here(r.0)) {
                    car.riders.retain(|r| here(r.0));
                    car.wish = [0.0; 2];
                }
                car.whistle -= dt;
            }
            stoke(t, world, look, dt);
        }
        self.electrify(dt);
        if self.beat % GUARD == 0 {
            self.watch(world);
        }
        let lost = self.derail(world);
        self.set_switches(world);
        self.lay_rails(world);
        if self.beat % GUARD == 0 {
            self.rig(world);
        }
        let mut i = 0;
        while i < self.trains.len() {
            self.run(world, i, dt);
            i += 1;
        }
        self.trains.retain(|t| !t.cars.is_empty());
        self.refresh_view();
        lost
    }

    /// Show a newly loaded train before the first simulation step.
    pub fn refresh_view(&mut self) {
        self.seen.clear();
        for t in &self.trains {
            self.seen.extend(t.cars.iter().map(|c| c.see(t.speed)));
        }
    }

    /// Vehicles without a rail below come off, the others stay.
    fn derail(&mut self, world: &World) -> Vec<(V3, Vec<(block::Id, u16)>)> {
        let mut lost = Vec::new();
        let mut torn = Vec::new();
        for t in &mut self.trains {
            let mut kept: Vec<Vec<Car>> = alloc::vec![Vec::new()];
            for mut car in core::mem::take(&mut t.cars) {
                match (car.front.renewed(world), car.rear.renewed(world)) {
                    (Some(front), Some(rear)) => {
                        (car.front, car.rear) = (front, rear);
                        kept.last_mut().unwrap().push(car);
                    }
                    _ => {
                        lost.push((add(car.front.point(), [0.0, 0.5, 0.0]), car.goods()));
                        kept.push(Vec::new());
                    }
                }
            }
            let mut parts = kept.into_iter().filter(|c| !c.is_empty());
            t.cars = parts.next().unwrap_or_default();
            torn.extend(parts.map(|cars| Train { cars, speed: t.speed, ..Train::default() }));
        }
        self.trains.extend(torn);
        self.trains.retain(|t| !t.cars.is_empty());
        lost
    }

    /// Drivers set the next switch before them. One that is run into from
    /// a side it does not lead to gives way by itself.
    fn set_switches(&mut self, world: &mut World) {
        let mut todo: Vec<(Cell, usize, i32)> = Vec::new();
        for t in &self.trains {
            let driver = t.cars.iter().find(|c| is_engine(c.kind) && c.wish[0] != 0.0);
            let turn = driver.map_or(0, |c| {
                let backwards = c.wish[0] < 0.0;
                if backwards { -c.wish[1] as i32 } else { c.wish[1] as i32 }
            });
            let speed = if t.speed.abs() > 0.05 { t.speed } else { driver.map_or(0.0, |c| c.wish[0] * c.sign()) };
            if speed == 0.0 {
                continue;
            }
            let mut spot = t.end(speed > 0.0).0;
            if turn != 0 {
                for _ in 0..9 {
                    let Some((cell, from)) = rail::beyond(world, spot.cell, spot.exit()) else { break };
                    if rail::is_switch(world, cell) {
                        todo.push((cell, rail::ends(rail::shape(world, cell).unwrap_or(0))[from].0, turn));
                        break;
                    }
                    let Some(shape) = rail::shape(world, cell) else { break };
                    spot = Spot { cell, shape, from, way: 0.0 };
                }
            }
            let end = t.end(speed > 0.0).0;
            let (d, high) = end.exit();
            if end.left() < 0.4 && !high && rail::beyond(world, end.cell, (d, false)).is_none() {
                let next = step(end.cell, AHEAD[d]);
                if rail::shape(world, next).is_some_and(|s| s < 6) {
                    todo.push((next, (d + 2) % 4, 0));
                }
            }
        }
        if todo.is_empty() {
            return;
        }
        let busy = self.cells(world);
        for (cell, from, turn) in todo.into_iter().filter(|t| !busy.contains(&t.0)) {
            if turn != 0 || rail::ends(rail::shape(world, cell).unwrap_or(0)).iter().all(|e| e.0 != from) {
                rail::set(world, cell, from, turn);
            }
        }
    }

    /// Track wagons at the end that goes ahead lay what is missing.
    fn lay_rails(&mut self, world: &mut World) {
        for i in 0..self.trains.len() {
            let t = &mut self.trains[i];
            let driver = t.cars.iter().find(|c| is_engine(c.kind) && c.wish[0] != 0.0 && !c.riders.is_empty());
            let wish = driver.map(|c| (c.riders[0].0, c.wish[0] * c.sign(), if c.wish[0] < 0.0 { -c.wish[1] } else { c.wish[1] } as i32));
            t.lays = false;
            // Not while it still rolls the other way.
            let Some((person, way, turn)) = wish.filter(|w| w.1 * t.speed >= 0.0) else {
                t.told = false;
                continue;
            };
            t.bent &= turn != 0;
            let (end, kind) = t.end(way > 0.0);
            if kind != LAYER {
                continue;
            }
            let Some((last, far)) = layer::last(world, end) else { continue };
            t.lays = true;
            if far > layer::READY {
                continue;
            }
            let turn = if t.bent || last.shape > 1 { 0 } else { turn };
            let lead = if way > 0.0 { 0 } else { t.cars.len() - 1 };
            let stock = if t.cars[lead].load.0 == RAIL && t.cars[lead].load.1 > 0 { Some(lead) } else { t.cars.iter().position(|c| c.load.0 == RAIL && c.load.1 > 0) };
            let busy = if stock.is_some() { self.cells(world) } else { BTreeSet::new() };
            let done = stock.ok_or(Halt::Empty).and_then(|_| layer::extend(world, last, turn, &busy));
            let t = &mut self.trains[i];
            match done {
                Ok(cell) => {
                    t.cars[stock.unwrap_or(lead)].load.1 -= 1;
                    t.told = false;
                    t.bent |= turn != 0;
                    self.laid.push(layer::middle(cell));
                }
                Err(why) if !t.told => {
                    t.told = true;
                    self.halts.push((person, why));
                }
                Err(_) => {}
            }
        }
    }

    fn run(&mut self, world: &World, i: usize, dt: f32) {
        let t = &mut self.trains[i];
        let mass = t.mass();
        let (mut push, mut driven, mut slope, mut curve) = (0.0, false, 0.0, false);
        for car in &t.cars {
            if car.kind == LOCO && !car.riders.is_empty() {
                driven = true;
                push += car.wish[0] * car.sign() * PULL * (car.steam * 4.0).min(1.0);
            }
            slope += car.front.ahead()[1] * car.mass() / mass;
            curve |= (2..6).contains(&car.front.shape) || (2..6).contains(&car.rear.shape);
        }
        // One driver rules all power cars of a train.
        if let Some(lead) = t.lead() {
            driven = true;
            push += lead * EXPRESS_PULL * t.cars.iter().filter(|c| c.kind == EXPRESS).map(|c| c.steam).sum::<f32>();
        }
        let engine = t.cars.iter().any(|c| is_engine(c.kind));
        let top = if t.cars.iter().all(|c| matches!(c.kind, EXPRESS | SALOON)) { EXPRESS_SPEED } else { TOP_SPEED };
        let wish: f32 = t.cars.iter().map(|c| c.wish[0] * c.sign()).sum();
        // The guard also takes the power away.
        if t.limit > 0.0 && t.speed.abs() > t.limit - 0.5 && push * t.speed > 0.0 {
            push = 0.0;
        }
        let force = push / mass * (1.0 - (t.speed * push.signum() / top).clamp(0.0, 1.0));
        t.speed += (force - slope * 5.0) * dt;
        // Rolling, the brake of an engine without a driver, and against the way.
        let mut hold = 0.35;
        if engine && (!driven || wish == 0.0) {
            hold = if driven { 1.6 } else { 6.0 };
            // It does not roll away on a slope.
            hold += slope.abs() * 5.0;
        }
        if wish * t.speed < 0.0 {
            hold = 7.0;
        }
        if curve && t.speed.abs() > CURVE {
            hold += 9.0;
        }
        if t.limit > 0.0 && t.speed.abs() > t.limit {
            hold += guard::BRAKES;
        }
        if t.lays && t.speed.abs() > layer::PACE {
            hold += 9.0;
        }
        t.speed -= t.speed.signum() * (hold * dt).min(t.speed.abs());
        if t.speed.abs() < 0.002 {
            t.speed = 0.0;
            return;
        }
        let way = t.speed.clamp(-60.0, 60.0) * dt;
        let head = way > 0.0;
        let (end, kind) = t.end(head);
        if self.meets(world, i, end, kind, way.abs()) {
            return;
        }
        let t = &mut self.trains[i];
        let [x, y, z] = end.go(world, way.abs() + 0.3).unwrap_or(end).cell;
        let moved: Vec<Option<(Spot, Spot)>> = t.cars.iter().map(|c| c.moved(world, way)).collect();
        let lead = if head { 0 } else { moved.len() - 1 };
        if moved[lead].is_none() || world.is_solid(x, y + 1, z) {
            if t.speed.abs() > 2.0 {
                self.bumps.push(end.point());
            }
            t.speed = 0.0;
            return;
        }
        // A gap in the track below the train tears it apart.
        let torn = if head { moved.iter().position(Option::is_none) } else { moved.iter().rposition(Option::is_none).map(|n| n + 1) };
        if let Some(n) = torn {
            let (cars, speed) = (t.cars.split_off(n), t.speed);
            self.trains.push(Train { cars, speed: if head { 0.0 } else { speed }, ..Train::default() });
            if !head {
                self.trains[i].speed = 0.0;
            }
            return;
        }
        for (car, spots) in t.cars.iter_mut().zip(moved.into_iter().flatten()) {
            (car.front, car.rear) = spots;
            car.roll = (car.roll + way * car.sign() / WHEEL).rem_euclid_turn();
        }
    }

    /// Power cars take from the wire over them what their driver wants.
    fn electrify(&mut self, dt: f32) {
        self.wire.wish.iter_mut().for_each(|w| *w = 0.0);
        for t in &mut self.trains {
            let wish = t.lead();
            let speed = t.speed.abs();
            for car in t.cars.iter_mut().filter(|c| c.kind == EXPRESS) {
                let section = self.wire.over(car.stands().0);
                let share = section.and_then(|s| self.wire.share.get(s)).copied().unwrap_or(0.0);
                // The arm on the roof goes up below a wire.
                car.fire = section.is_some() as u8 as f32;
                car.steam += (share - car.steam) * (dt * 4.0).min(1.0);
                if let (Some(all), Some(wish)) = (section.and_then(|s| self.wire.wish.get_mut(s)), wish) {
                    *all += RATED * wish.abs() * (AT_REST + (1.0 - AT_REST) * (speed / EXPRESS_SPEED).min(1.0));
                }
            }
            // The coaches have light as long as one of them has power.
            let live = t.cars.iter().filter(|c| c.kind == EXPRESS).map(|c| c.steam).fold(0.0, f32::max);
            t.cars.iter_mut().filter(|c| c.kind == SALOON).for_each(|c| c.steam = live);
        }
    }

    /// The guard looks ahead for every fast electric train.
    fn watch(&mut self, world: &World) {
        for i in 0..self.trains.len() {
            let t = &self.trains[i];
            if t.speed.abs() < FAST || t.cars.iter().all(|c| c.kind != EXPRESS) {
                self.trains[i].limit = 0.0;
                continue;
            }
            let mut busy = BTreeSet::new();
            self.trains.iter().enumerate().filter(|o| o.0 != i).for_each(|o| o.1.cells(world, &mut busy));
            let limit = guard::limit(world, t.end(t.speed > 0.0).0, t.speed, CURVE, &busy);
            self.trains[i].limit = limit.max(0.1);
        }
    }

    /// Track wagons with masts on board set them as they pass.
    fn rig(&mut self, world: &mut World) {
        for t in &mut self.trains {
            if t.speed.abs() < 0.1 {
                continue;
            }
            for car in t.cars.iter_mut().filter(|c| c.kind == LAYER && c.load.0 == GANTRY && c.load.1 > 0) {
                if overhead::plant(world, car.front.cell) {
                    car.load.1 -= 1;
                    self.laid.push(layer::middle(car.front.cell));
                }
            }
        }
    }

    /// Whether another vehicle is right before the end of a train. Ends of
    /// trains are coupled when they touch.
    fn meets(&mut self, world: &World, i: usize, end: Spot, kind: block::Id, way: f32) -> bool {
        // Bogies of the others: train, whether outermost, at the head, kind.
        let mut others: Vec<(usize, bool, bool, block::Id, V3)> = Vec::new();
        for (j, t) in self.trains.iter().enumerate() {
            let last = t.cars.len() - 1;
            for (n, c) in t.cars.iter().enumerate() {
                let own = j == i;
                if length(sub(c.front.point(), end.point())) > 5.0 {
                    continue;
                }
                others.push((j, n == 0 && !own, true, c.kind, c.front.point()));
                others.push((j, n == last && !own, false, c.kind, c.rear.point()));
            }
        }
        let found = (1..=8).find_map(|k| {
            let far = k as f32 * 0.2;
            let p = end.go(world, far)?.point();
            let hit = others.iter().find(|o| length(sub(o.4, p)) < 0.13)?;
            Some((*hit, far))
        });
        let Some(((j, outermost, at_head, other, _), far)) = found else { return false };
        if far - 0.1 > gap(kind, other) + way {
            return false;
        }
        if !outermost {
            self.trains[i].speed = 0.0;
            return true;
        }
        let head = self.trains[i].speed > 0.0;
        // The other one looks the same way when its far end is the head.
        if at_head == head {
            self.trains[j].turn_round();
        }
        let mut other = core::mem::take(&mut self.trains[j]);
        let own = &mut self.trains[i];
        if (own.speed - other.speed).abs() > 0.6 {
            self.bumps.push(end.point());
        }
        let (a, b) = (own.mass(), other.mass());
        own.speed = (own.speed * a + other.speed * b) / (a + b);
        if head {
            other.cars.append(&mut own.cars);
            own.cars = other.cars;
        } else {
            own.cars.append(&mut other.cars);
        }
        self.trains.swap_remove(j);
        true
    }
}

trait Angle {
    fn rem_euclid_turn(self) -> f32;
}

impl Angle for f32 {
    /// The same angle within one turn.
    fn rem_euclid_turn(self) -> f32 {
        const ROUND: f32 = core::f32::consts::TAU;
        self - floor(self / ROUND) as f32 * ROUND
    }
}

/// Fire, water and steam of the engines.
fn stoke(t: &mut Train, world: &World, look: bool, dt: f32) {
    for i in 0..t.cars.len() {
        if t.cars[i].kind != LOCO {
            continue;
        }
        if t.cars[i].coal == 0 {
            // A wagon with coal in the train serves as tender.
            if let Some(tender) = t.cars.iter_mut().find(|c| c.load.0 == block::COAL_ORE && c.load.1 > 0) {
                tender.load.1 -= 1;
                t.cars[i].coal = 1;
            }
        }
        let car = &mut t.cars[i];
        if car.riders.is_empty() {
            // The fire is kept, nothing burns away.
            continue;
        }
        if car.fire <= 0.0 && car.coal > 0 && car.water > 0.0 {
            car.coal -= 1;
            car.fire = PIECE;
        }
        let mut gain = -0.012;
        if car.fire > 0.0 {
            car.fire -= dt;
            gain = if car.water > 0.0 { 0.085 } else { gain };
        }
        let work = car.wish[0].abs() * 0.045 + if car.whistle > 0.0 { 0.03 } else { 0.0 };
        car.steam = (car.steam + (gain - work) * dt).clamp(0.0, 1.0);
        car.water = (car.water - (0.0002 + car.wish[0].abs() * 0.0008) * dt).max(0.0);
        if look && car.water < 0.98 && water_near(world, car.stands().0) {
            car.water = (car.water + 0.09).min(1.0);
        }
    }
}

fn water_near(world: &World, at: V3) -> bool {
    let [x, y, z] = cell(at);
    (-3..=3).any(|dx| (-3..=3).any(|dz| (-3..=3).any(|dy| world.get_block(x + dx, y + dy, z + dz) == block::WATER)))
}
