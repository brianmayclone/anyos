//! One way along the streets with its timetable, for the cars of the town: the
//! ambulance, the patrols and whoever runs away from them.

use alloc::vec;
use alloc::vec::Vec;

use super::island::place;
use super::waste::{Ways, STOP};
use super::world::World;

/// How long somebody waits before looking again for a way that is gone, and
/// the longest anybody stands anywhere.
pub const LOOK: u64 = 5000;
pub const STAND: u64 = 100_000;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Ride {
    /// When it departs, up to `STOP` in the future, and when it is there.
    pub since: u64,
    pub until: u64,
    /// It stands on the only field of its route, for want of a way or on purpose.
    pub stuck: bool,
    /// Fields of the way and milliseconds to each. A change of the roads does
    /// not change a ride that has begun.
    pub route: Vec<u16>,
    pub times: Vec<u32>,
}

impl Ride {
    /// Where its way ends.
    pub fn end(&self) -> usize {
        self.route.last().map_or(0, |i| usize::from(*i))
    }
    /// How many fields are behind it at that time.
    pub fn passed(&self, now: u64) -> usize {
        let ms = now.saturating_sub(self.since);
        self.times.partition_point(|t| u64::from(*t) <= ms).saturating_sub(1)
    }
    pub fn field_at(&self, now: u64) -> u16 {
        self.route[self.passed(now)]
    }
    /// From when to when it is on each field.
    fn stays(&self) -> impl Iterator<Item = (u16, u64, u64)> + '_ {
        self.route.iter().enumerate().map(|(k, i)| (*i, self.since + u64::from(self.times[k]), self.times.get(k + 1).map_or(self.until.max(self.since) + 1, |t| self.since + u64::from(*t))))
    }
    /// The first moment from `from` on when both are on the same field.
    pub fn meets(&self, other: &Ride, from: u64) -> Option<u64> {
        self.stays().filter_map(|(i, a, b)| {
            other.stays().filter(|o| o.0 == i).map(|(_, c, d)| (a.max(c).max(from), b.min(d))).filter(|(a, b)| a < b).map(|t| t.0).min()
        }).min()
    }
    pub(super) fn sound(&self, w: &World) -> bool {
        let steps = |a: u16, b: u16| { let ([x, y], [p, q]) = (place(usize::from(a)), place(usize::from(b))); (x - p).abs() + (y - q).abs() };
        self.until >= w.now && self.since <= w.now + STOP
            && !self.route.is_empty() && self.route.len() == self.times.len() && self.route.len() <= w.fields.len()
            && self.times[0] == 0 && self.times.windows(2).all(|t| t[0] < t[1])
            && self.route.iter().all(|i| usize::from(*i) < w.fields.len())
            && self.route.windows(2).all(|p| steps(p[0], p[1]) == 1)
            && (!self.stuck || self.route.len() == 1)
            && if self.stuck { self.until >= self.since && self.until <= self.since + STAND } else { self.until == self.since + u64::from(self.times[self.times.len() - 1]) }
    }
}

impl World {
    /// A ride to a field that can be reached. `pace` is how long it takes, in
    /// hundredths of what a cart needs.
    pub(super) fn ride(&self, ways: &Ways, end: usize, wait: u64, pace: u32) -> Ride {
        let (route, mut times) = self.timetable(ways, end);
        times.iter_mut().for_each(|t| *t = *t * pace / 100);
        let since = self.now + wait;
        let until = since + u64::from(times[times.len() - 1]);
        Ride { since, until, stuck: false, route, times }
    }
    /// It stays where it is for a while.
    pub(super) fn stand(&self, here: usize, ms: u64) -> Ride {
        Ride { since: self.now, until: self.now + ms, stuck: true, route: vec![here as u16], times: vec![0] }
    }
    /// Forget everything that was to happen here and matches.
    pub(super) fn unschedule(&mut self, gone: impl Fn(super::time::Event) -> bool) {
        let here = self.here;
        self.calendar.heap.retain(|e| e.0 .2 != here || !gone(e.0 .3));
    }
}
