//! A household supports two children alongside the regular workforce. A cohort
//! stays together until it graduates. All references are local building IDs,
//! so moving a building preserves attained skills and clears local assignments.

use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Reverse;

use super::goods::Good;
use super::mood::{apart, NEAR};
use super::seasons::LENGTH;
use super::world::World;
use super::{Kind, Refused};

/// One permanent second shift adds four children to the school's twelve.
pub const SHIFT: i64 = 200;
pub const FIELD_COUNT: usize = 9;
const GROUP: u8 = 2;
const YEAR: u64 = 4 * LENGTH;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Education {
    pub children: u8,
    pub lessons: u8,
    /// Seasons spent waiting for school, or since the second lesson.
    pub waiting: u16,
    pub school: Option<u16>,
    pub business: Option<u16>,
    pub mentor: Option<u16>,
    pub started: u64,
    /// Graduates have joined the workforce, and the next cohort waits for spring.
    pub graduated: bool,
    pub shift: bool,
    /// End of the qualified team's year at a producing building.
    pub until: u64,
}

impl Education {
    pub fn packed(mut self) -> Self {
        self.school = None;
        self.clear_contract();
        self
    }

    fn clear_contract(&mut self) {
        self.mentor = None;
        self.business = None;
        self.started = 0;
    }

    pub fn fields(self) -> [u64; FIELD_COUNT] {
        let id = |v: Option<u16>| v.map_or(0, |n| u64::from(n) + 1);
        [
            u64::from(self.children),
            u64::from(self.lessons),
            u64::from(self.waiting),
            id(self.school),
            id(self.business),
            id(self.mentor),
            self.started,
            u64::from(self.graduated) | (u64::from(self.shift) << 1),
            self.until,
        ]
    }

    pub fn from_fields(v: [u64; FIELD_COUNT]) -> Option<Self> {
        let id = |x: u64| u16::try_from(x.checked_sub(1)?).ok();
        if !matches!(v[0], 0 | 2) || v[1] > 2 || v[3..6].iter().any(|&x| x > 65_536) || v[7] > 3 {
            return None;
        }
        let e = Self {
            children: v[0] as u8,
            lessons: v[1] as u8,
            waiting: u16::try_from(v[2]).ok()?,
            school: id(v[3]),
            business: id(v[4]),
            mentor: id(v[5]),
            started: v[6],
            graduated: v[7] & 1 != 0,
            shift: v[7] & 2 != 0,
            until: v[8],
        };
        if (e.lessons == 2 && e.waiting >= 4)
            || e.business.is_some() != e.mentor.is_some()
            || (e.business.is_none() && e.started != 0)
            || (e.lessons < 2 && e.business.is_some())
            || (e.lessons == 2 && e.school.is_some())
            || (e.children == 0 && (e.lessons > 0 || e.waiting > 0 || e.school.is_some()))
            || (e.graduated && e.children > 0)
        {
            return None;
        }
        Some(e)
    }

    pub fn valid_for(self, kind: Kind) -> bool {
        match kind {
            Kind::House => !self.shift && self.until == 0,
            Kind::School => {
                Self {
                    shift: self.shift,
                    ..Self::default()
                } == self
            }
            _ if kind.spec().recipe.is_some_and(|r| !r.gives.is_empty()) => {
                Self {
                    until: self.until,
                    ..Self::default()
                } == self
            }
            _ => self == Self::default(),
        }
    }
}

impl World {
    pub fn children(&self) -> u32 {
        self.all().map(|(_, b)| u32::from(b.education.children)).sum()
    }

    pub fn child_count(&self, home: u16) -> u16 {
        self.building(home).map_or(0, |h| u16::from(h.education.children))
    }

    pub fn school_capacity(&self, school: u16) -> u16 {
        self.building(school)
            .filter(|b| b.kind == Kind::School)
            .map_or(0, |b| if b.education.shift { 16 } else { 12 + self.extra_seats(school) })
    }

    pub fn class_size(&self, school: u16) -> u16 {
        self.all()
            .filter(|(_, b)| b.education.school == Some(school))
            .map(|(_, b)| u16::from(b.education.children))
            .sum()
    }

    pub fn near_child_place(&self, home: u16, kind: Kind) -> Option<u16> {
        self.place_for(home, kind).filter(|&n| self.opened(n))
    }

    pub fn birth(&mut self, home: u16) {
        let Some(h) = self.building_mut(home).filter(|h| h.kind == Kind::House && h.people > 0) else {
            return;
        };
        if h.education.children > 0 || h.education.graduated {
            return;
        }
        h.education.children = GROUP;
        // A new family gets the closest free classroom, with priorities
        // recalculated if the nearest school already has a full roster.
        let school = self
            .place_for(home, Kind::School)
            .filter(|&s| self.building(s).is_some_and(|b| b.on));
        if let Some(school) = school {
            if self.class_size(school) >= self.school_capacity(school) {
                self.assign_classes();
            } else {
                self.building_mut(home).unwrap().education.school = Some(school);
            }
        }
    }

    pub fn can_second_shift(&self, school: u16) -> Result<(), Refused> {
        let b = self.building(school).filter(|b| b.kind == Kind::School).ok_or(Refused::Nothing)?;
        if b.education.shift {
            return Err(Refused::Busy);
        }
        if self.crowns < SHIFT {
            return Err(Refused::Crowns);
        }
        Ok(())
    }

    pub(super) fn second_shift(&mut self, school: u16) -> Result<(), Refused> {
        self.can_second_shift(school)?;
        self.pay(SHIFT, &[])?;
        self.building_mut(school).unwrap().education.shift = true;
        self.assign_classes();
        Ok(())
    }

    /// Oldest waiting groups first, with kindergarten priority on ties.
    /// A list of candidate pairs also lets overflow move to its next nearest school.
    pub fn assign_classes(&mut self) {
        let mut free = vec![0u16; self.buildings.len()];
        let mut schools = Vec::new();
        let mut gardens = Vec::new();
        let mut order = Vec::new();
        for (n, b) in self.all().filter(|(_, b)| b.on) {
            match b.kind {
                Kind::School => {
                    free[n as usize] = self.school_capacity(n);
                    schools.push(n);
                }
                Kind::Kindergarten => gardens.push(n),
                _ => {}
            }
        }
        for (home, h) in self.all().filter(|(_, h)| h.education.children > 0 && h.education.lessons < 2) {
            let care = gardens.iter().any(|&k| self.building(k).is_some_and(|g| apart(h, g) <= NEAR));
            for &school in &schools {
                let distance = apart(h, self.building(school).unwrap());
                if distance <= NEAR {
                    order.push((Reverse(h.education.waiting), !care, distance, home, school));
                }
            }
        }
        for b in self.buildings.iter_mut().flatten() {
            b.education.school = None;
        }
        order.sort_unstable();
        for (_, _, _, home, school) in order {
            let seats = &mut free[school as usize];
            if *seats == 0 {
                continue;
            }
            let e = &mut self.building_mut(home).unwrap().education;
            if e.school.is_none() {
                e.school = Some(school);
                *seats -= u16::from(e.children);
            }
        }
    }

    pub fn is_employer(&self, n: u16) -> bool {
        self.building(n)
            .is_some_and(|b| b.kind.spec().recipe.is_some_and(|r| !r.gives.is_empty()))
    }

    pub fn trained(&self, n: u16) -> bool {
        self.building(n).is_some_and(|b| b.education.until > self.now)
    }

    pub fn free_mentor(&self) -> Option<u16> {
        let occupied: Vec<_> = self.all().filter_map(|(_, h)| h.education.mentor).collect();
        self.all()
            .find(|(n, b)| b.kind == Kind::Makerspace && b.on && !occupied.contains(n))
            .map(|(n, _)| n)
    }

    pub fn can_apprentice(&self, home: u16, business: u16) -> Result<(), Refused> {
        let h = self.building(home).filter(|h| h.kind == Kind::House).ok_or(Refused::Nothing)?;
        if h.education.business == Some(business) {
            return Ok(());
        }
        if !self.is_employer(business) {
            return Err(Refused::Nothing);
        }
        if h.education.children == 0
            || h.education.lessons != 2
            || !self.building(business).is_some_and(|b| b.on)
            || h.education.business.is_some()
            || self.trained(business)
            || self.all().any(|(_, h)| h.education.business == Some(business))
        {
            return Err(Refused::Busy);
        }
        if self.free_mentor().is_none() {
            return Err(Refused::NoBench);
        }
        Ok(())
    }

    pub(super) fn apprentice(&mut self, home: u16, business: u16) -> Result<(), Refused> {
        self.can_apprentice(home, business)?;
        if self.building(home).unwrap().education.business == Some(business) {
            self.building_mut(home).unwrap().education.clear_contract();
            return Ok(());
        }
        let maker = self.free_mentor().ok_or(Refused::NoBench)?;
        let now = self.now;
        let e = &mut self.building_mut(home).unwrap().education;
        e.mentor = Some(maker);
        e.business = Some(business);
        e.started = now;
        Ok(())
    }

    pub fn education_season(&mut self) {
        let now = self.now;
        let spring = self.season_index() % 4 == 0;
        for n in 0..self.buildings.len() as u16 {
            let Some(h) = self.building(n).filter(|b| b.kind == Kind::House && b.people > 0) else {
                continue;
            };
            let mut e = h.education;
            let was_family = e.children > 0;
            if e.children == 0 {
                if !spring && e.graduated {
                    continue;
                }
                e = Education {
                    children: GROUP,
                    ..Education::default()
                };
            } else if e.lessons < 2 {
                if e.school
                    .is_some_and(|s| self.building(s).is_some_and(|b| b.kind == Kind::School && b.on))
                {
                    e.lessons += 1;
                    e.waiting = 0;
                } else {
                    e.waiting = e.waiting.saturating_add(1);
                }
            } else if let (Some(business), Some(mentor)) = (e.business, e.mentor) {
                if now.saturating_sub(e.started) < LENGTH
                    || self.stock[Good::Tool as usize] < 1
                    || !self.building(mentor).is_some_and(|b| b.on)
                    || !self.building(business).is_some_and(|b| b.on)
                {
                    continue;
                }
                self.stock[Good::Tool as usize] -= 1;
                self.building_mut(business).unwrap().education.until = now + YEAR;
                e = Education {
                    graduated: true,
                    ..Education::default()
                };
            } else {
                e.waiting = e.waiting.saturating_add(1);
                if e.waiting >= 4 {
                    e = Education {
                        graduated: true,
                        ..Education::default()
                    };
                }
            }
            if e.graduated && was_family { self.book(super::annals::Line::Graduates, 1); }
            self.building_mut(n).unwrap().education = e;
            if was_family != (e.children > 0) { self.ask(n); }
        }
        self.assign_classes();
    }

    /// Free reservations before a building number can be reused.
    pub fn education_remove(&mut self, n: u16) {
        if !self
            .building(n)
            .is_some_and(|b| matches!(b.kind, Kind::School | Kind::Makerspace) || self.is_employer(n))
        {
            return;
        }
        for b in self.buildings.iter_mut().flatten() {
            let e = &mut b.education;
            if e.school == Some(n) {
                e.school = None;
            }
            if e.business == Some(n) || e.mentor == Some(n) {
                e.clear_contract();
            }
        }
    }

    /// Check island-local references after all buildings have been loaded.
    pub fn education_valid(&self) -> bool {
        let mut seats = vec![0u16; self.buildings.len()];
        let mut occupied = vec![false; self.buildings.len()];
        for (_, b) in self.all() {
            let e = b.education;
            if !e.valid_for(b.kind) || (e.children > 0 && b.people == 0) || e.started > self.now || e.until > self.now.saturating_add(YEAR)
            {
                return false;
            }
            if let Some(n) = e.school {
                if !self.building(n).is_some_and(|s| s.kind == Kind::School && apart(b, s) <= NEAR) {
                    return false;
                }
                seats[n as usize] += u16::from(e.children);
                if seats[n as usize] > self.school_capacity(n) {
                    return false;
                }
            }
            if let (Some(n), Some(m)) = (e.business, e.mentor) {
                if !self.is_employer(n)
                    || !self.building(m).is_some_and(|b| b.kind == Kind::Makerspace)
                    || occupied[n as usize]
                    || occupied[m as usize]
                {
                    return false;
                }
                occupied[n as usize] = true;
                occupied[m as usize] = true;
            }
        }
        true
    }
}
