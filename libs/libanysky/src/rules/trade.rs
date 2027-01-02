//! Airships of traders come to every dock and follow the standing orders.

use super::goods::{self, Good};
use super::kinds::Kind;
use super::time::Event;
use super::world::{Note, World};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Deal {
    #[default]
    None,
    /// Sell what is above the level.
    Sell,
    /// Buy until the level is reached.
    Buy,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Order {
    pub deal: Deal,
    pub level: u16,
}

impl Default for Order {
    fn default() -> Self {
        Order { deal: Deal::None, level: 40 }
    }
}

pub const EVERY: u64 = 180_000;
/// How long a ship stays at the dock.
pub const STAY: u64 = 40_000;
/// Pieces of one kind a ship takes or brings.
const HOLD: i32 = 40;

impl World {
    pub(super) fn trader(&mut self, n: u16) {
        if self.building(n).is_none_or(|b| b.kind != Kind::Dock) {
            return;
        }
        if self.site == super::sites::Site::Orbit {
            return;
        }
        self.at(self.now + EVERY, Event::Trader(n));
        let now = self.now;
        if let Some(b) = self.building_mut(n) {
            b.visit = Some(now);
        }
        if self.way_to_depot(n).is_none() {
            return;
        }
        let mut sum = 0;
        for good in goods::ALL {
            let order = self.orders[good as usize];
            let stock = &mut self.stock[good as usize];
            let gap = i32::from(order.level) - *stock;
            match order.deal {
                Deal::Sell if gap < 0 => {
                    let pieces = (-gap).min(HOLD);
                    *stock -= pieces;
                    self.paper_sale(good, pieces as u32);
                    sum += i64::from(pieces) * good.price();
                }
                Deal::Buy if gap > 0 => {
                    let pieces = i64::from(gap.min(HOLD)).min((self.crowns + sum).max(0) / (2 * good.price().max(1)));
                    *stock += pieces as i32;
                    sum -= pieces * 2 * good.price();
                }
                _ => {}
            }
        }
        self.crowns += sum;
        self.earned += sum.max(0);
        self.book(super::annals::Line::Trade, sum);
        if sum != 0 {
            self.say(Note::Traded(sum));
        }
    }
}

pub fn asks(good: Good) -> i64 {
    2 * good.price()
}
