//! Calls for the contractor. There is one crew for each isle. Whoever calls
//! while it is out pays at once and waits in line.
use super::{Refused, World, HELP, MOBILE, PRICE};

/// The way of the contractor to any place.
const TRIP: u64 = 30_000;
/// A full repair, and a service before anything breaks.
const REPAIR: u64 = 45_000;
const SERVICE: u64 = 20_000;

impl World {
    /// How long a crew with parts is busy on site.
    pub(super) fn repair_time(&self, target: u16) -> u64 {
        if self.repair_part(target).is_some() { REPAIR } else { SERVICE }
    }

    /// The place in the line of those who wait for the contractor, from 1.
    pub fn repair_place(&self, n: u16) -> Option<usize> {
        self.maintenance.calls.iter().position(|&c| c == n).map(|i| i + 1)
    }

    /// Milliseconds until the contractor arrives: at this one in line, or at
    /// the next one who calls.
    pub fn call_eta(&self, n: u16) -> u64 {
        let calls = &self.maintenance.calls;
        let ahead = self.repair_place(n).map_or(calls.len(), |place| place - 1);
        let out = self.maintenance.jobs.iter().find(|j| j.crew == MOBILE).map_or(0, |j| j.back.saturating_sub(self.now));
        out + calls[..ahead].iter().map(|&c| TRIP + self.repair_time(c)).sum::<u64>() + TRIP
    }

    pub(super) fn call(&mut self, n: u16) -> Result<(), Refused> {
        self.pay(PRICE, &[])?;
        self.maintenance.calls.push(n);
        self.next_call();
        Ok(())
    }

    /// Give back the money as long as nobody is on the way.
    pub(super) fn cancel_call(&mut self, n: u16) -> Result<(), Refused> {
        let place = self.repair_place(n).ok_or(Refused::Nothing)?;
        self.maintenance.calls.remove(place - 1);
        self.crowns += PRICE;
        Ok(())
    }

    /// Send the contractor to the next in line. One who lacks specialists
    /// must not hold up the others.
    pub(super) fn next_call(&mut self) {
        if self.maintenance.jobs.iter().any(|j| j.crew == MOBILE) { return; }
        let Some(i) = self.maintenance.calls.iter().position(|&n| self.check_repair_crew(n).is_ok()) else { return };
        let n = self.maintenance.calls.remove(i);
        self.send_repair(n, MOBILE, TRIP);
    }

    /// A line of calls as it is in a saved game: everybody is worn, and
    /// nobody waits twice or while a crew is there.
    pub(super) fn valid_call(m: &super::Maintenance, n: u16) -> bool {
        n != MOBILE && n != HELP && m.wear.contains_key(&n) && !m.calls.contains(&n) && m.jobs.iter().all(|j| j.target != n)
    }
}
