//! Drones that fly from one isle to another. A tower with such an order
//! carries one good to a tower over there and does nothing else.

use super::carts::{Cart, Trip, LOADING};
use super::goods::Good;
use super::kinds::Kind;
use super::people::NEEDS;
use super::sites::Site;
use super::drones::spec;
use super::world::World;
use super::Refused;

/// A cart with such a goal flies to the isle with this number.
pub const ISLE: u16 = 0xFF00;


impl World {
    /// Hundreds of metres they manage with one charge.
    pub fn leap(&self) -> u64 {
        self.drone_leap(self.drone_level())
    }
    pub fn can_relay(&self, to: u8) -> Result<(), Refused> {
        self.relay_range(to, self.leap())
    }
    pub fn tower_relay(&self, tower: u16, to: u8) -> Result<(), Refused> {
        self.relay_range(to, self.drone_leap(self.tower_level(tower)))
    }
    fn relay_range(&self, to: u8, limit: u64) -> Result<(), Refused> {
        if to == self.here || to as usize >= self.isles.len() {
            return Err(Refused::NoIsle);
        }
        let ends = [self.site, self.site_of(to)];
        if ends.contains(&Site::Orbit) {
            return Err(Refused::NoAir);
        }
        if ends[0].far(ends[1]) > limit {
            return Err(Refused::TooFar);
        }
        self.buildings_of(to).any(|b| b.kind == Kind::Drones).then_some(()).ok_or(Refused::NoTower)
    }
    pub(super) fn relay(&mut self, tower: u16, order: Option<(u8, Good)>) -> Result<(), Refused> {
        if let Some((to, _)) = order {
            self.tower_relay(tower, to)?;
        }
        self.building_mut(tower).filter(|b| b.kind == Kind::Drones).ok_or(Refused::Nothing)?.relay = order;
        Ok(())
    }

    /// The next flight over, if there is something to carry.
    pub(super) fn next_leap(&mut self, (to, good): (u8, Good), level: u8) -> Option<Cart> {
        self.relay_range(to, self.drone_leap(level)).ok()?;
        let kept = NEEDS.iter().position(|k| k.0 == good).map_or(0, |k| 2 * self.kept[k]).max(10);
        let n = (self.stock[good as usize] - kept).min(i32::from(spec(level).capacity));
        if n <= 0 {
            return None;
        }
        self.stock[good as usize] -= n;
        let far = self.site.far(self.site_of(to)) * spec(level).pace * if self.storm > 0 { 2 } else { 1 };
        Some(Cart { trip: Trip::Out, other: ISLE + u16::from(to), load: Some((good, n as u16)), since: self.now, until: self.now + LOADING + far, ..Cart::default() })
    }
    /// It is there. What finds no room flies back.
    pub(super) fn leapt(&mut self, cart: &mut Cart) {
        let Some((good, n)) = cart.load.take() else { return };
        let home = self.here;
        self.enter((cart.other - ISLE) as u8);
        let put = i32::from(n).min(self.room() - self.stock[good as usize]).max(0);
        self.stock[good as usize] += put;
        self.enter(home);
        let left = n - put as u16;
        cart.load = (left > 0).then_some((good, left));
    }
}
