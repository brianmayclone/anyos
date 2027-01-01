//! A large dump truck fills the road. The rules have found a way for every
//! cart already; here the carts turn, or stand where the rules stop them.

use super::*;
use crate::view::haulers::{self, Wide};

/// As much road as the truck takes, without the kerbs for those on foot.
const TRUCK: Body = Body { ahead: 0.98, back: 1.02, side: 0.375 };

/// To see whether a route has changed.
pub(super) fn sign(route: &[u16]) -> u32 {
    route.iter().fold(route.len() as u32, |h, i| hash(h ^ u32::from(*i)))
}

impl Mover {
    /// Whether the cart of the rules is still on the trip that one sees.
    fn same_trip(&self, cart: &Cart) -> bool {
        let Some(e) = &self.errand else { return false };
        cart.other == e.other && match cart.trip {
            Trip::Out => e.rest > 0.0 && cart.since < e.until,
            Trip::Back => e.rest <= 0.0,
            Trip::Idle => false,
        }
    }

    /// The rules sent this cart another way: from here on it follows that one.
    pub(super) fn turn_back(&mut self, world: &World, grid: &mut Grid, cart: &Cart) {
        if !grid.closed.is_empty() || cart.route.is_empty() || !self.same_trip(cart) {
            return;
        }
        let (Who::Cart(depot, c), Some(old), Some(e)) = (self.who, self.path.clone(), self.errand.as_mut()) else { return };
        if cart.trip == Trip::Out {
            // It arrives later than it was told when it left.
            e.until = cart.until.max(cart.since + 1);
        }
        let route = sign(&cart.route);
        if e.route == route {
            return;
        }
        let mut way: Vec<_> = cart.route.iter().map(|i| place(usize::from(*i))).collect();
        if cart.trip == Trip::Back {
            way.reverse();
        }
        e.route = route;
        if old.fields == way || !open(world, &way) {
            return;
        }
        let Some(home) = yard(world, depot, c, way.first().copied()) else { return };
        let path = Path::errand(world, &way, &home, self.body);
        let here = (self.way / GAP) as usize;
        let at = if cart.trip == Trip::Out { here } else { path.stop + here.saturating_sub(old.stop) };
        if at + 1 >= path.len() {
            return;
        }
        // Only where both ways are still the same.
        let (a, b) = (old.at(self.way), path.at(at as f32 * GAP));
        if (a.at[0] - b.at[0]).abs() + (a.at[2] - b.at[2]).abs() < 0.2 && cos(a.turn - b.turn) > 0.8 {
            let speed = self.speed;
            let load = self.load;
            if self.enter(grid, Rc::new(path), at) {
                (self.speed, self.load) = (speed, load);
            }
        }
    }

    /// How far along its path a cart may go that has to wait for a truck.
    pub(super) fn aside(&self, grid: &Grid, path: &Path, cart: &Cart) -> Option<f32> {
        /// Steps between its middle and the field it must not enter.
        const BUMPER: usize = 5;
        if !grid.closed.is_empty() || !self.same_trip(cart) {
            return None;
        }
        let next = place(usize::from(*cart.route.get(cart.waiting?)?));
        let here = (self.way / GAP) as usize;
        let end = if cart.trip == Trip::Out { path.stop } else { path.len() - 1 };
        let at = (here..=end).find(|i| { let p = path.spots[*i].at; [floor(p[0]) as i32, floor(p[2]) as i32] == next })?;
        Some((at.saturating_sub(BUMPER) as f32 * GAP).max(self.way))
    }
}

impl Street {
    /// Nobody enters the road in front of a large truck.
    pub(super) fn make_room(&mut self, world: &World) -> Vec<Wide> {
        let large = haulers::wide(world);
        if !world.filling() {
            self.hauled.clear();
        }
        let mut cells = Vec::new();
        for t in &large {
            for f in &t.fields {
                if !self.hauled.contains(f) { self.hauled.push(*f); }
            }
            for (at, turn) in core::iter::once(&(t.at, t.turn)).chain(&t.ahead) {
                cover(world, &Spot { at: *at, turn: *turn, floor: 0.0, rise: 0.0 }, TRUCK, &[], &mut cells);
            }
        }
        for c in cells {
            if self.grid.cars[usize::from(c)] == NOBODY {
                self.grid.cars[usize::from(c)] = LARGE;
                self.things.push(c);
            }
        }
        large
    }

    /// Whoever is beside a large truck squeezes onto the edge of the road.
    pub(super) fn squeeze(&mut self, large: &[Wide], past: f32) {
        /// From the middle of the truck to the middle of a cart beside it.
        const EDGE: f32 = 0.56;
        for m in self.movers.iter_mut().filter(|m| matches!(m.who, Who::Cart(..) | Who::Bus(_))) {
            if large.is_empty() && m.beside == [0.0; 2] {
                continue;
            }
            let mut to = [0.0; 2];
            for t in large.iter().filter(|t| m.out && (t.at[1] - m.at[1]).abs() < 0.5) {
                let d = [cos(t.turn), -sin(t.turn)];
                let q = [m.at[0] - t.at[0], m.at[2] - t.at[2]];
                let (along, across) = (q[0] * d[0] + q[1] * d[1], q[0] * d[1] - q[1] * d[0]);
                let near = 1.0 - smooth(0.35, 1.2, along.abs() - TRUCK.ahead - m.body.ahead);
                if across.abs() < EDGE && near > 0.0 {
                    let more = (if across < 0.0 { -EDGE } else { EDGE } - across) * near;
                    to = [to[0] + d[1] * more, to[1] - d[0] * more];
                }
            }
            for k in 0..2 {
                m.beside[k] += (to[k] - m.beside[k]) * (past * 8.0).min(1.0);
                if m.beside[k].abs() < 0.001 { m.beside[k] = 0.0; }
            }
            self.caught += u32::from(m.out && large.iter().any(|t| {
                let d = [cos(t.turn), -sin(t.turn)];
                let q = [m.at[0] + m.beside[0] - t.at[0], m.at[2] + m.beside[1] - t.at[2]];
                let (along, across) = (q[0] * d[0] + q[1] * d[1], q[0] * d[1] - q[1] * d[0]);
                (t.at[1] - m.at[1]).abs() < 0.5 && along.abs() < TRUCK.ahead + m.body.ahead && across.abs() < TRUCK.side + m.body.side - 0.06
            }));
        }
    }
}
