//! The books of a town: what each season brought and cost, how long the
//! warmth lasted, who finished school, who was sick and what was stolen. Each
//! isle has its own. Nothing in here changes the game, it only tells.

use super::goods::Good::Briquette;
use super::kinds::Kind;
use super::people::needs;
use super::world::{Note, World};

/// What is counted. The first four are crowns.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Line {
    Taxes,
    /// Goods sold less goods bought, may be below zero.
    Trade,
    Upkeep,
    Projects,
    /// Groups of children that finished their training.
    Graduates,
    /// Minutes of winter in which every house that heats had briquettes, and all of them.
    Warm,
    Winter,
    /// Groups that fell sick, and those who were treated.
    Sick,
    Treated,
    /// Thefts that were tried and prevented, and pieces that are gone.
    Attempts,
    Prevented,
    Lost,
}
pub const LINES: usize = 12;
/// What the office sums up every morning.
pub const DAILY: [Line; 5] = [Line::Sick, Line::Treated, Line::Attempts, Line::Prevented, Line::Lost];
/// Seasons that stay in the books.
pub const KEPT: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Season(pub [i64; LINES]);

impl Season {
    pub fn of(&self, line: Line) -> i64 {
        self.0[line as usize]
    }
    /// What is left after everything that comes again and again.
    pub fn balance(&self) -> i64 {
        self.of(Line::Taxes) + self.of(Line::Trade) - self.of(Line::Upkeep) - self.of(Line::Projects)
    }
    pub fn with(mut self, other: &Season) -> Season {
        self.0.iter_mut().zip(other.0).for_each(|(a, b)| *a += b);
        self
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Annals {
    pub now: Season,
    /// The seasons before, the latest first.
    pub past: [Season; KEPT],
    /// How many were closed.
    pub closed: u32,
    /// What the last whole year brought, from spring to spring.
    pub year: Option<Season>,
    /// The same lines as in `DAILY`, since the last morning and for the day before.
    pub today: [u32; DAILY.len()],
    pub yesterday: [u32; DAILY.len()],
}

/// Buildings a town has for everybody, in the order of the books.
pub const PUBLIC: [Kind; 10] = [Kind::Council, Kind::School, Kind::Kindergarten, Kind::Playground, Kind::WasteYard, Kind::Practice, Kind::Ambulance, Kind::Hospital, Kind::GuardPost, Kind::Precinct];

impl World {
    pub(super) fn book(&mut self, line: Line, n: i64) {
        self.annals.now.0[line as usize] += n;
        if let Some(k) = DAILY.iter().position(|l| *l == line) { self.annals.today[k] = self.annals.today[k].saturating_add(n as u32); }
    }

    /// Every minute of winter: does anybody freeze?
    pub(super) fn feel_cold(&mut self) {
        if self.season_index() % 4 != 3 { return; }
        let heats = |level: u8| needs(level).iter().position(|t| t.0 == Briquette);
        let mut warm = self.all().filter(|(_, b)| b.kind == Kind::House && b.people > 0).filter_map(|(_, b)| Some(b.content & 1 << heats(b.level)? != 0)).peekable();
        if warm.peek().is_none() { return; }
        let all = warm.all(|w| w);
        drop(warm);
        self.book(Line::Winter, 1);
        self.book(Line::Warm, i64::from(all));
    }

    /// A day has begun. The office tells what there was, if there was anything.
    pub(super) fn close_day(&mut self) {
        let a = &mut self.annals;
        a.yesterday = core::mem::take(&mut a.today);
        if a.yesterday.iter().any(|n| *n > 0) && self.council_here().is_some() {
            let said = self.annals.yesterday;
            self.say(Note::Morning(self.site, said));
        }
    }

    /// The season is over, before anything of the new one is paid.
    pub(super) fn close_books(&mut self) {
        let a = &mut self.annals;
        a.past.rotate_right(1);
        a.past[0] = core::mem::take(&mut a.now);
        a.closed += 1;
        if self.season_index() % 4 != 0 { return; }
        let a = &mut self.annals;
        // Who began in the middle of a year hears about what there was.
        let count = (a.closed as usize).min(KEPT);
        a.year = Some(a.past[..count].iter().fold(Season::default(), |sum, s| sum.with(s)));
        if self.council_here().is_some() {
            self.say(Note::Annual(self.site));
        }
    }

    /// Public buildings here, how many of them and what they cost in a minute.
    pub fn public_costs(&self) -> impl Iterator<Item = (Kind, usize, i64)> + '_ {
        PUBLIC.into_iter().filter_map(|kind| {
            let n = self.all().filter(|(_, b)| b.kind == kind && b.on).count();
            (n > 0).then(|| (kind, n, n as i64 * kind.spec().upkeep))
        })
    }
    /// What all buildings here cost in a minute.
    pub fn upkeep(&self) -> i64 {
        self.all().filter(|(_, b)| b.on).map(|(_, b)| b.kind.spec().upkeep).sum()
    }
}
