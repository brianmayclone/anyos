//! What the town office takes care of for one season: a warming parlour, a
//! second shift at a school, a playground on wheels, a doctor on the road or
//! one more night watch. The player chooses it beforehand and it is paid once
//! when the season begins. Nothing goes on by itself after that.

use alloc::vec::Vec;
use core::cmp::Reverse;

use super::council::SEEN;
use super::goods::Good::{self, *};
use super::island::{place, Top};
use super::kinds::Kind;
use super::mood::{apart, NEAR};
use super::people::needs;
use super::seasons::{demand, LENGTH};
use super::world::{Building, Note, World};
use super::Refused;

/// Projects of a town hall. An office has one.
pub const SLOTS: usize = 2;
/// Places a school gets for one season.
pub const SEATS: u16 = 4;
/// Half minutes of one season, after each of them a house takes what it needs.
const BEATS: u32 = (LENGTH / 30_000) as u32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Project {
    /// Halves what houses around this depot need more in winter.
    Warmth(u16),
    /// Four more places at this school.
    Shift(u16),
    /// A playground on wheels on this road field.
    Play(u16),
    /// Two more places for the sick around this depot.
    Surgery(u16),
    /// Somebody guards this depot all night.
    Watch(u16),
}
pub const COUNT: usize = 5;
pub const NAMES: [&str; COUNT] = ["Wärmestube", "Zweite Schulschicht", "Mobiler Spielplatz", "Mobile Sprechstunde", "Zusätzliche Nachtstreife"];

impl Project {
    pub fn from(what: u8, at: u16) -> Option<Project> {
        Some(match what {
            0 => Project::Warmth(at),
            1 => Project::Shift(at),
            2 => Project::Play(at),
            3 => Project::Surgery(at),
            4 => Project::Watch(at),
            _ => return None,
        })
    }
    /// Which kind of project it is, and the building or the field it is for.
    pub fn parts(self) -> (u8, u16) {
        match self {
            Project::Warmth(n) => (0, n),
            Project::Shift(n) => (1, n),
            Project::Play(n) => (2, n),
            Project::Surgery(n) => (3, n),
            Project::Watch(n) => (4, n),
        }
    }
    pub fn what(self) -> u8 {
        self.parts().0
    }
    pub fn name(self) -> &'static str {
        NAMES[usize::from(self.what())]
    }
    pub fn price(self) -> (i64, &'static [(Good, u16)]) {
        match self {
            Project::Warmth(_) => (90, &[(Steel, 4)]),
            Project::Shift(_) => (60, &[(Cloth, 2)]),
            Project::Play(_) => (50, &[(Tool, 2)]),
            Project::Surgery(_) => (110, &[(Cloth, 2)]),
            Project::Watch(_) => (80, &[(Brass, 2)]),
        }
    }
    /// The building it is for.
    fn building(self) -> Option<u16> {
        if let Project::Play(_) = self { None } else { Some(self.parts().1) }
    }
}

/// What was missing when a season began, so that the place stayed free.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Short {
    pub project: Project,
    pub crowns: i64,
    pub good: Option<(Good, u16)>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Projects {
    /// For the next season. Not paid yet.
    pub planned: [Option<Project>; SLOTS],
    /// Paid, until the season ends.
    pub active: [Option<Project>; SLOTS],
    pub short: [Option<Short>; SLOTS],
    /// The people have asked for an office.
    pub asked: bool,
}

/// How many projects an office of this level looks after.
pub fn slots(level: u8) -> usize {
    if level > 1 { SLOTS } else { 1 }
}

impl World {
    /// The depot a house belongs to: the one with the shortest way.
    pub fn depot_of(&self, house: u16) -> Option<u16> {
        self.all().filter(|(_, b)| b.kind == Kind::Depot).filter_map(|(d, b)| b.reach.iter().find(|r| r.0 == house).map(|r| (r.1, d))).min().map(|d| d.1)
    }
    /// The houses around a depot, without the empty ones.
    pub fn area_of(&self, depot: u16) -> Vec<u16> {
        self.all().filter(|(_, b)| b.kind == Kind::House && b.people > 0).map(|(n, _)| n).filter(|n| self.depot_of(*n) == Some(depot)).collect()
    }
    /// What houses around a depot go without, and how many of them.
    pub fn shortages(&self, depot: u16) -> Vec<(Good, usize)> {
        let mut list: Vec<(Good, usize)> = Vec::new();
        for n in self.area_of(depot) {
            let Some(b) = self.building(n) else { continue };
            for (good, _) in needs(b.level).iter().enumerate().filter(|(i, _)| b.content & (1 << i) == 0).map(|(_, t)| t) {
                match list.iter_mut().find(|l| l.0 == *good) {
                    Some(l) => l.1 += 1,
                    None => list.push((*good, 1)),
                }
            }
        }
        list
    }

    /// Whether the people of this house go to a warming parlour in that
    /// season. The next one counts with what is planned.
    pub fn warmed(&self, house: u16, season: u64) -> bool {
        if season % 4 != 3 { return false; }
        let list = if season == self.season_index() { &self.projects.active } else { &self.projects.planned };
        list.iter().flatten().any(|p| matches!(p, Project::Warmth(d) if self.depot_of(house) == Some(*d)))
    }
    /// Thousandths of a piece a house uses in half a minute. Everything that
    /// takes, keeps or forecasts goods for houses asks here.
    pub fn uses(&self, house: u16, good: Good, base: u32, season: u64) -> u32 {
        let people = self.building(house).map_or(0, |b| b.people);
        let whole = demand(season, good, base, people);
        if good == Briquette && self.warmed(house, season) {
            (u32::from(people) * base * 9).div_ceil(8)
        } else {
            whole
        }
    }
    /// Places a project adds to a school.
    pub(super) fn extra_seats(&self, school: u16) -> u16 {
        if self.projects.active.contains(&Some(Project::Shift(school))) { SEATS } else { 0 }
    }
    /// The field of a playground on wheels that this house has in its lane.
    pub fn mobile_play(&self, house: u16) -> Option<u16> {
        let h = self.building(house)?;
        self.projects.active.iter().flatten().find_map(|p| match p {
            Project::Play(i) if in_lane(h, *i) => Some(*i),
            _ => None,
        })
    }

    /// The houses that get something from a project, as it looks now.
    pub fn served_by(&self, project: Project) -> Vec<u16> {
        match project {
            Project::Warmth(d) => self.area_of(d).into_iter().filter(|n| self.building(*n).is_some_and(|b| b.level > 1)).collect(),
            Project::Surgery(d) => self.area_of(d),
            Project::Watch(_) => Vec::new(),
            Project::Play(i) => self.all().filter(|(_, b)| b.kind == Kind::House && b.education.children > 0 && in_lane(b, i)).map(|(n, _)| n).collect(),
            Project::Shift(s) => {
                let Some(school) = self.building(s) else { return Vec::new() };
                self.all().filter(|(_, b)| b.education.children > 0 && b.education.lessons < 2 && b.education.school.is_none() && apart(b, school) <= NEAR).map(|(n, _)| n).collect()
            }
        }
    }
    /// Briquettes a warming parlour saves in a whole winter.
    pub fn warmth_saves(&self, depot: u16) -> u32 {
        let base = needs(2)[2].1;
        let more = |n: u16| { let people = self.building(n).map_or(0, |b| b.people); demand(3, Briquette, base, people) - (u32::from(people) * base * 9).div_ceil(8) };
        self.served_by(Project::Warmth(depot)).into_iter().map(more).sum::<u32>() * BEATS / 1000
    }

    /// Whether there is anything to do for it where it should be.
    fn project_fits(&self, project: Project) -> Result<(), Refused> {
        let is = |n: u16, kind: Kind| self.building(n).is_some_and(|b| b.kind == kind);
        let (there, why) = match project {
            Project::Warmth(d) | Project::Surgery(d) | Project::Watch(d) => (is(d, Kind::Depot), Refused::Nothing),
            Project::Shift(s) if self.building(s).is_some_and(|b| b.education.shift) => (false, Refused::Busy),
            Project::Shift(s) => (is(s, Kind::School), Refused::Nothing),
            Project::Play(i) => (self.fields.get(usize::from(i)).is_some_and(|f| f.top == Top::Road), Refused::NoLane),
        };
        if there { Ok(()) } else { Err(why) }
    }
    /// Whether this can be chosen for the next season. Money and goods are
    /// only asked for when that begins.
    pub fn can_plan(&self, project: Project) -> Result<(), Refused> {
        let (_, b) = self.council_here().ok_or(Refused::NoOffice)?;
        self.project_fits(project)?;
        if matches!(project, Project::Warmth(_)) && self.season_index() % 4 != 2 {
            return Err(Refused::NotWinter);
        }
        // Another place for the same project takes its old place.
        let others = self.projects.planned.iter().flatten().filter(|p| p.what() != project.what()).count();
        if others >= slots(b.level) { Err(Refused::Slots) } else { Ok(()) }
    }
    pub(super) fn plan_project(&mut self, project: Project) -> Result<(), Refused> {
        self.can_plan(project)?;
        let list = &mut self.projects.planned;
        let k = list.iter().position(|p| p.is_some_and(|p| p.what() == project.what())).or_else(|| list.iter().position(Option::is_none)).ok_or(Refused::Slots)?;
        list[k] = Some(project);
        Ok(())
    }
    pub(super) fn drop_project(&mut self, what: u8) -> Result<(), Refused> {
        let old = self.projects.planned.iter_mut().find(|p| p.is_some_and(|p| p.what() == what)).ok_or(Refused::Nothing)?;
        *old = None;
        Ok(())
    }
    /// What is missing to pay for it now.
    pub fn project_lacks(&self, project: Project) -> Option<Short> {
        let (crowns, goods) = project.price();
        let good = goods.iter().find_map(|(g, n)| { let lacks = i32::from(*n) - self.stock[*g as usize]; (lacks > 0).then_some((*g, lacks as u16)) });
        let crowns = (crowns - self.crowns).max(0);
        (crowns > 0 || good.is_some()).then_some(Short { project, crowns, good })
    }

    /// A season begins: what was planned is paid, or its place stays free.
    pub(super) fn projects_season(&mut self) {
        let planned = core::mem::take(&mut self.projects.planned);
        (self.projects.active, self.projects.short) = ([None; SLOTS], [None; SLOTS]);
        let Some(room) = self.council_here().map(|(_, b)| if b.on { slots(b.level) } else { 0 }) else { return };
        for (k, project) in planned.into_iter().flatten().take(room).enumerate() {
            if self.project_fits(project).is_err() { continue; }
            if let Some(short) = self.project_lacks(project) {
                self.projects.short[k] = Some(short);
            } else {
                let (crowns, goods) = project.price();
                if self.pay(crowns, goods).is_err() { continue; }
                self.projects.active[k] = Some(project);
                self.book(super::annals::Line::Projects, crowns);
            }
            let begun = self.projects.active[k].is_some();
            self.say(Note::Service(self.site, project.what(), begun));
        }
    }

    /// People ask for an office once, as soon as there are enough of them.
    pub(super) fn ask_for_office(&mut self) {
        if self.projects.asked || !self.is_town() { return; }
        self.projects.asked = true;
        if self.council_here().is_none() { self.say(Note::Office(self.site)); }
    }

    /// Whether they still wait for it.
    pub fn wants_office(&self) -> bool {
        self.projects.asked && self.council_here().is_none()
    }

    /// A building is taken away, and with the office all it takes care of.
    pub(super) fn projects_remove(&mut self, n: u16, kind: Kind) {
        let p = &mut self.projects;
        if kind == Kind::Council {
            (p.planned, p.active, p.short) = Default::default();
        }
        for project in p.planned.iter_mut().chain(&mut p.active) {
            if project.is_some_and(|p| p.building() == Some(n)) { *project = None; }
        }
    }
    /// A road is gone, and with it the playground that stood there.
    pub(super) fn find_playground(&mut self) {
        let fields = &self.fields;
        for project in self.projects.planned.iter_mut().chain(&mut self.projects.active) {
            if let Some(Project::Play(i)) = *project {
                if fields[usize::from(i)].top != Top::Road { *project = None; }
            }
        }
    }
    /// Road fields for a playground, each where most families live that no
    /// earlier one reaches.
    pub fn lanes(&self, most: usize) -> Vec<u16> {
        let mut homes: Vec<&Building> = self.all().map(|(_, b)| b).filter(|b| b.kind == Kind::House && b.education.children > 0).collect();
        let roads: Vec<u16> = (0..self.fields.len()).filter(|i| self.fields[*i].top == Top::Road).map(|i| i as u16).collect();
        let mut list = Vec::new();
        while list.len() < most && !homes.is_empty() {
            let count = |i: u16| homes.iter().filter(|h| in_lane(h, i)).count();
            let Some((_, Reverse(i))) = roads.iter().map(|i| (count(*i), Reverse(*i))).max().filter(|b| b.0 > 0) else { break };
            list.push(i);
            homes.retain(|h| !in_lane(h, i));
        }
        list
    }
}

/// Whether a house stands in the lane around this field.
fn in_lane(house: &Building, field: u16) -> bool {
    let [x, y] = place(usize::from(field));
    apart(house, &Building::new(Kind::BrassLamp, x, y, 0)) <= SEEN
}

impl Projects {
    pub(super) fn sound(&self, w: &World) -> bool {
        let level = w.council_here().map_or(0, |(_, b)| slots(b.level));
        let fits = |list: &[Option<Project>; SLOTS]| {
            let all: Vec<Project> = list.iter().flatten().copied().collect();
            all.len() <= level && all.iter().enumerate().all(|(k, p)| !all[..k].iter().any(|o| o.what() == p.what()))
                // A second shift that was bought for good does no harm to one that is paid.
                && all.iter().all(|p| matches!(w.project_fits(*p), Ok(()) | Err(Refused::Busy)))
        };
        fits(&self.planned) && fits(&self.active) && self.short.iter().flatten().count() <= level
    }
}
