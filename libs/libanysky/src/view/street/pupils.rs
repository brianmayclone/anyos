//! School runs use the same pavements and crossing reservations as all other
//! pedestrians. Afternoon journeys follow the family to the nearest playground.

use super::*;
use crate::rules::weather::DAY;

#[derive(Default)]
pub(super) struct Journeys {
    checked: Option<u64>,
    /// In house order. A change of school can change the road to take.
    trips: Vec<(u16, u16, Vec<[i32; 2]>)>,
}

impl Journeys {
    pub(super) fn clear(&mut self) {
        self.checked = None;
        self.trips.clear();
    }

    pub(super) fn trip(&self, house: u16) -> Option<(u16, &[[i32; 2]])> {
        let i = self.trips.binary_search_by_key(&house, |r| r.0).ok()?;
        let (_, to, way) = &self.trips[i];
        Some((*to, way))
    }

    pub(super) fn refresh(&mut self, world: &World) {
        // Check for changed assignments or closed destinations every ten
        // seconds. Building or removing a street resets the cache at once.
        let slot = world.now / 10_000;
        let part = world.now % DAY;
        if world.storm > 0 || part >= DAY / 2 {
            self.clear();
            return;
        }
        if self.checked == Some(slot) {
            return;
        }
        self.checked = Some(slot);
        self.trips.clear();
        let morning = part < DAY / 4;
        let place = if morning { Kind::Kindergarten } else { Kind::Playground };
        let nearby = world.all().any(|(i, b)| b.kind == place && world.opened(i));
        let local = |home| if nearby { world.near_child_place(home, place) } else { None };
        for (n, b) in world.all().filter(|(_, b)| b.kind == Kind::House && b.people > 0 && b.education.children > 0) {
            let class = b.education;
            let goal = if morning && class.lessons < 2 {
                class.school.filter(|&i| world.opened(i)).or_else(|| local(n))
            } else if morning {
                class.business.filter(|&i| world.opened(i))
            } else {
                local(n)
            };
            let Some(to) = goal else { continue };
            if let Some(way) = meet::walk(world, n, to).filter(|w| walks(world, w)) {
                self.trips.push((n, to, way));
            }
        }
    }
}

/// Ordinary residents use slots below 32. Choose two repeatable child models
/// outside that range, keeping the same appearance on the way home.
pub(super) fn slots(house: u16) -> impl Iterator<Item = u32> {
    (32..HIRED).filter(move |&k| actors::age(seed(house, k)) == Age::Child)
}
