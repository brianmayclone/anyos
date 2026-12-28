//! What the villages make, use up and lack. Every village has its own trades,
//! so goods are cheap in one and dear in another, and carrying them pays.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::block;
use crate::land::{dice, mix, Region};
use crate::physics::Cell;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Trade {
    Farmer = 0,
    Baker = 1,
    Woodcutter = 2,
    Carpenter = 3,
    Miner = 4,
    Smith = 5,
    Mason = 6,
    Glazier = 7,
    Herder = 8,
    Electrician = 9,
}

type Goods = &'static [(block::Id, f32)];

impl Trade {
    pub const ALL: [Trade; 10] = [
        Self::Farmer, Self::Baker, Self::Woodcutter, Self::Carpenter, Self::Miner, Self::Smith, Self::Mason, Self::Glazier, Self::Herder, Self::Electrician,
    ];
    pub fn from_u8(v: u8) -> Option<Self> {
        Self::ALL.get(v as usize).copied()
    }
    pub fn name(self) -> &'static str {
        ["Farmer", "Baker", "Woodcutter", "Carpenter", "Miner", "Smith", "Mason", "Glazier", "Herder", "Electrician"][self as usize]
    }
    /// What a minute of work needs, and what comes out. The first is what
    /// they are known for.
    fn work(self) -> (Goods, Goods) {
        match self {
            Self::Farmer => (&[], &[(block::WHEAT, 1.6), (block::HAY, 0.5)]),
            Self::Baker => (&[(block::WHEAT, 0.8), (block::WOOD_LOG, 0.1)], &[(block::BREAD, 0.8)]),
            Self::Woodcutter => (&[], &[(block::WOOD_LOG, 1.2), (block::SAPLING, 0.1)]),
            Self::Carpenter => (&[(block::WOOD_LOG, 0.4)], &[(block::WOOD_PLANKS, 1.6), (block::LADDER, 0.4)]),
            Self::Miner => (&[(block::BREAD, 0.1)], &[(block::COAL_ORE, 0.7), (block::IRON_ORE, 0.35)]),
            Self::Smith => (&[(block::IRON_ORE, 0.25), (block::COAL_ORE, 0.3)], &[(block::RAIL, 1.4), (block::WHEEL, 0.15)]),
            Self::Mason => (&[(block::CLAY, 0.3)], &[(block::BRICK, 1.0), (block::COBBLESTONE, 0.6)]),
            Self::Glazier => (&[(block::SAND, 0.7), (block::COAL_ORE, 0.1)], &[(block::GLASS, 0.4)]),
            Self::Herder => (&[(block::HAY, 0.2)], &[(block::WOOL, 0.5), (block::HIDE, 0.15), (block::HONEY, 0.12)]),
            Self::Electrician => (&[(block::IRON_ORE, 0.1), (block::GLASS, 0.1)], &[(block::LAMP, 0.2), (block::CABLE, 0.8), (block::BATTERY, 0.05)]),
        }
    }
    pub fn makes(self) -> Goods {
        self.work().1
    }
    pub fn needs(self) -> Goods {
        self.work().0
    }
}

/// Everything villages deal in: value of one, and how many are plenty.
pub const GOODS: [(block::Id, f32, f32); 29] = [
    (block::WHEAT, 1.5, 60.0),
    (block::HAY, 2.0, 24.0),
    (block::BREAD, 3.0, 40.0),
    (block::WOOD_LOG, 2.0, 60.0),
    (block::SAPLING, 2.0, 10.0),
    (block::WOOD_PLANKS, 0.7, 90.0),
    (block::LADDER, 0.8, 24.0),
    (block::COAL_ORE, 3.0, 40.0),
    (block::IRON_ORE, 6.0, 24.0),
    (block::RAIL, 1.2, 80.0),
    (block::WHEEL, 5.0, 10.0),
    (block::CLAY, 1.6, 30.0),
    (block::BRICK, 1.2, 60.0),
    (block::COBBLESTONE, 0.6, 60.0),
    (block::SAND, 0.8, 40.0),
    (block::GLASS, 3.0, 24.0),
    (block::WOOL, 4.0, 20.0),
    (block::HIDE, 5.0, 12.0),
    (block::LAMP, 6.0, 10.0),
    (block::CABLE, 1.4, 40.0),
    (block::BATTERY, 9.0, 5.0),
    (block::FISH, 4.0, 16.0),
    (block::ROAST, 5.0, 12.0),
    (block::TORCH, 0.6, 40.0),
    (block::SALT, 4.0, 10.0),
    (block::FERTILIZER, 4.0, 10.0),
    (block::SOAP, 6.0, 8.0),
    (block::HONEY, 6.0, 10.0),
    (block::CANDLE, 1.5, 24.0),
];

/// Trades in one village.
const HERE: usize = 5;
/// Minutes that are made up for at most.
const LONG: u32 = 240;
/// Share of everything that is used up in a minute, and what pedlars bring.
const USED: f32 = 0.015;
const BROUGHT: f32 = 0.004;
/// How much more a village with electric light makes and gives.
const BRIGHT: f32 = 1.25;
/// What each step of a good or bad name changes about a price.
const NAME: f32 = 0.03;
/// Villagers with more anger do not deal.
pub const ANGRY: f32 = 0.5;

fn value(id: block::Id) -> (f32, f32) {
    GOODS.iter().find(|g| g.0 == id).map_or((2.0, 20.0), |g| (g.1, g.2))
}

#[derive(Clone, PartialEq, Debug)]
pub struct Market {
    pub trades: [Trade; HERE],
    pub stock: BTreeMap<block::Id, f32>,
    /// The minute it was last looked at.
    pub seen: u32,
    /// Anger about broken houses.
    pub grudge: f32,
    /// Electric light: they work longer, make more and are glad.
    pub lit: bool,
}

/// Somebody wants the first and gives the second.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Favour {
    pub want: (block::Id, u16),
    pub give: (block::Id, u16),
}

impl Market {
    fn new(at: Cell, region: Region, now: u32) -> Self {
        // What the land gives comes first.
        let (first, second) = match region {
            Region::Forest => (Trade::Woodcutter, Trade::Carpenter),
            Region::North => (Trade::Herder, Trade::Miner),
            Region::Mountains => (Trade::Miner, Trade::Smith),
            Region::Desert => (Trade::Glazier, Trade::Mason),
            Region::Meadow => (Trade::Farmer, Trade::Baker),
        };
        let mut trades = [first; HERE];
        let mut n = dice(at[1] as u32, at[0], at[2], 50);
        trades[1] = if n & 1 == 0 { second } else { Trade::Miner };
        for i in 1..HERE {
            while trades[..i].contains(&trades[i]) {
                n = mix(n.wrapping_add(77));
                trades[i] = Trade::ALL[n as usize % Trade::ALL.len()];
            }
        }
        let mut stock = BTreeMap::new();
        for (id, _, plenty) in GOODS {
            n = mix(n);
            stock.insert(id, plenty * (0.3 + (n % 64) as f32 / 90.0));
        }
        Self { trades, stock, seen: now.saturating_sub(LONG), grudge: 0.0, lit: false }
    }

    fn has(&self, id: block::Id) -> f32 {
        self.stock.get(&id).copied().unwrap_or(0.0)
    }

    /// 1 is just enough, more is scarce.
    pub fn scarce(&self, id: block::Id) -> f32 {
        let plenty = value(id).1;
        plenty * 1.25 / (self.has(id) + plenty * 0.25)
    }

    pub fn price(&self, id: block::Id) -> f32 {
        value(id).0 * self.scarce(id)
    }

    fn minute(&mut self) {
        for (id, _, plenty) in GOODS {
            let stock = self.stock.entry(id).or_default();
            *stock += plenty * BROUGHT - *stock * USED;
        }
        let more = if self.lit { BRIGHT } else { 1.0 };
        for trade in self.trades {
            let (needs, makes) = trade.work();
            // Nobody makes what lies around already.
            let full = self.has(makes[0].0) > value(makes[0].0).1 * 1.8;
            if full || needs.iter().any(|n| self.has(n.0) < n.1) {
                continue;
            }
            needs.iter().for_each(|n| *self.stock.entry(n.0).or_default() -= n.1);
            makes.iter().for_each(|m| *self.stock.entry(m.0).or_default() += m.1 * more);
        }
        self.grudge = (self.grudge - 0.02 * more).max(0.0);
    }

    fn catch_up(&mut self, now: u32) {
        let left = now.saturating_sub(self.seen).min(LONG);
        (0..left).for_each(|_| self.minute());
        self.seen = now;
    }

    pub fn trade_of(&self, house: u8) -> Trade {
        self.trades[house as usize % HERE]
    }

    /// What somebody offers who has been done `done` favours.
    #[allow(dead_code)] // Tests ask it.
    pub fn offer(&self, house: u8, done: u16) -> Favour {
        self.offer_to(house, done, 0)
    }

    /// The same to somebody people talk about, well or badly.
    pub fn offer_to(&self, house: u8, done: u16, fame: i8) -> Favour {
        let trade = self.trade_of(house);
        // Their own work, the best of it that is there.
        let own = trade.makes().iter().map(|m| m.0).filter(|id| self.has(*id) >= 2.0);
        let give = own.min_by(|a, b| self.scarce(*a).total_cmp(&self.scarce(*b))).unwrap_or(trade.makes()[0].0);
        let mut wants: Vec<block::Id> = GOODS.iter().map(|g| g.0).filter(|id| *id != give && !trade.makes().iter().any(|m| m.0 == *id)).collect();
        let need = |id: block::Id| self.scarce(id) + trade.needs().iter().any(|n| n.0 == id) as u8 as f32 * 1.2;
        wants.sort_by(|a, b| need(*b).total_cmp(&need(*a)));
        let want = wants[(mix(done as u32 ^ (house as u32) << 8) % 3) as usize];
        // Friends get a better price, and dare to ask for more.
        let friend = done.min(8) as f32;
        let (cost, worth) = (self.price(want), self.price(give));
        let count = ((12.0 + friend * 3.0) / cost + 0.5).clamp(1.0, 32.0) as u16;
        let fair = count as f32 * cost * (0.8 + friend * 0.025) * if self.lit { BRIGHT } else { 1.0 } * (1.0 + fame as f32 * NAME) / worth;
        let most = (self.has(give) * 0.6).clamp(1.0, 64.0);
        let more = fair.clamp(1.0, most) as u16;
        // With little to give, little is asked for.
        let count = if fair > most { ((count as f32 * most / fair) as u16).max(1) } else { count };
        Favour { want: (want, count), give: (give, more) }
    }

    pub fn swap(&mut self, f: &Favour) {
        *self.stock.entry(f.want.0).or_default() += f.want.1 as f32;
        let left = self.stock.entry(f.give.0).or_default();
        *left = (*left - f.give.1 as f32).max(0.0);
        self.grudge = (self.grudge - 0.1).max(0.0);
    }
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Markets {
    /// Minutes of the world, and the seconds since the last one.
    pub now: u32,
    pub rest: f32,
    pub all: BTreeMap<Cell, Market>,
}

impl Markets {
    pub fn pass(&mut self, dt: f32) {
        self.rest += dt;
        if self.rest >= 60.0 {
            self.rest -= 60.0;
            self.now += 1;
        }
    }

    /// The market of the village at a place, as it is by now.
    pub fn at(&mut self, at: Cell, region: Region) -> &mut Market {
        let now = self.now;
        let market = self.all.entry(at).or_insert_with(|| Market::new(at, region, now));
        market.catch_up(now);
        market
    }

    /// What another village would pay more for than this one, and does not
    /// lie around there.
    pub fn gap(&self, here: Cell, there: Cell) -> Option<(block::Id, f32)> {
        let (a, b) = (self.all.get(&here)?, self.all.get(&there)?);
        GOODS
            .iter()
            .map(|g| (g.0, b.scarce(g.0) / a.scarce(g.0)))
            .filter(|g| g.1 > 1.3 && b.scarce(g.0) > 1.0)
            .max_by(|x, y| x.1.total_cmp(&y.1))
    }
}
