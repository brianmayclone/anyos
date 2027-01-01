//! The press keeps facts, not translated headlines. News is collected even
//! when another island is in view or the message tray is already full.

use alloc::string::String;
use alloc::vec::Vec;
use super::goods::{self, Good};
use super::pleas::{Plea, WISHES};
use super::sites::{self, Site};
use super::space::{self, Mission};
use super::weather::DAY;
use super::world::{Note, World};
use super::{research, ships, Kind};

const KEEP: usize = 12;
/// From so many heaps on somebody writes a letter.
const COMPLAINT: usize = 6;
const FIRSTS: usize = space::COUNT + 1;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Story {
    Dawn,
    Research(u8),
    Colony,
    Flight(Mission),
    Idea,
    Discovery,
    Salvage(Good, u16),
    Ship(u8),
    Gale(u8),
    Festival(u8, u32),
    Output(Good, u64),
    /// Somebody writes about so many heaps in the streets.
    Litter(u8),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Report {
    pub site: Site,
    pub story: Story,
}

impl Report {
    fn rank(self) -> u8 {
        match self.story {
            Story::Colony | Story::Flight(_) => 5,
            Story::Festival(..) => 6,
            Story::Research(_) | Story::Discovery | Story::Ship(_) => 4,
            Story::Idea | Story::Salvage(..) => 3,
            Story::Gale(_) => 2,
            Story::Output(..) | Story::Litter(_) => 1,
            Story::Dawn => 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Advert {
    pub site: Site,
    pub plea: Plea,
}

/// All figures are as of publication, including the ranking in the market column.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Issue {
    pub number: u32,
    pub day: u32,
    pub mast: String,
    pub lead: Option<Report>,
    pub second: Option<Report>,
    pub extra: bool,
    pub market: Vec<(Good, u64)>,
    pub people: u32,
    pub change: i64,
    pub ad: Option<Advert>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Paper {
    pub name: String,
    /// One switch for all islands. Each local print run needs one bundle of cloth.
    pub press_on: bool,
    pub delivered: u32,
    pub column: u8,
    pub latest: Vec<Issue>,
    pub firsts: Vec<Issue>,
    pub number: u32,
    headlines: [Option<Report>; sites::COUNT],
    printed: [u32; sites::COUNT],
    sales: [u64; goods::COUNT],
    yesterday: Option<(u32, [u64; goods::COUNT])>,
    ads: Vec<(Advert, u32)>,
}

impl Default for Paper {
    fn default() -> Self {
        Self {
            press_on: false, delivered: 0, name: String::new(), column: 0, latest: Vec::new(), firsts: Vec::new(), number: 0,
            headlines: [None; sites::COUNT], printed: [0; sites::COUNT], sales: [0; goods::COUNT],
            yesterday: None, ads: Vec::new(),
        }
    }
}

impl Paper {
    /// Bound specials also appear in the daily stack until they age out.
    pub fn issues(&self) -> impl Iterator<Item = &Issue> + Clone {
        self.latest.iter().rev().chain(self.firsts.iter().rev().filter(|i| self.latest.first().is_none_or(|n| i.number < n.number)))
    }

    fn offer(&mut self, report: Report) {
        let slot = &mut self.headlines[report.site as usize];
        if slot.is_none_or(|old| report.rank() > old.rank()) {
            *slot = Some(report);
        }
    }

    fn press(&mut self, mut issue: Issue) {
        self.number = self.number.saturating_add(1);
        issue.number = self.number;
        issue.mast = self.name.clone();
        if let Some(r) = issue.lead {
            self.printed[r.site as usize] = issue.number;
        }
        if issue.extra && self.firsts.len() < FIRSTS {
            self.firsts.push(issue.clone());
        }
        if self.latest.len() == KEEP {
            self.latest.remove(0);
        }
        self.latest.push(issue);
    }
}

impl World {
    pub fn paper_plea(&self, site: Site) -> Option<Plea> {
        let k = self.isle_at(site)?;
        let (plea, buildings) = if k == self.here {
            (self.plea?, &self.buildings)
        } else {
            let isle = &self.isles[k as usize];
            (isle.plea?, &isle.buildings)
        };
        let b = buildings.get(plea.house as usize)?.as_ref()?;
        (plea.until > self.now && b.kind == Kind::House && b.people > 0).then_some(plea)
    }

    pub fn paper_ad(&self) -> Option<Advert> {
        sites::ALL.iter().filter_map(|&site| Some(Advert { site, plea: self.paper_plea(site)? }))
            .min_by_key(|a| a.plea.until)
    }

    pub(super) fn paper_sale(&mut self, good: Good, pieces: u32) {
        let total = &mut self.paper.sales[good as usize];
        *total = total.saturating_add(u64::from(pieces) * good.price() as u64);
    }

    pub(super) fn paper_note(&mut self, note: Note) {
        let mut site = self.site;
        let mut extra = false;
        let story = match note {
            Note::Studied(topic) => Story::Research(topic as u8),
            Note::Settled(at) => {
                site = at;
                extra = !self.paper.firsts.iter().any(|n| matches!(n.lead, Some(Report { story: Story::Colony, .. })));
                Story::Colony
            }
            Note::Flown(m) => {
                site = m.plan().from;
                extra = self.flown[m as usize] == 1;
                Story::Flight(m)
            }
            Note::Sighted(at) => {
                site = at;
                Story::Discovery
            }
            Note::Found(good, count) => Story::Salvage(good, count),
            Note::Launched(class) => Story::Ship(class as u8),
            Note::Idea => Story::Idea,
            Note::Storm(level) => Story::Gale(level),
            Note::Plea(at, _) => {
                // Place a classified as soon as the wish arrives. A game day
                // lasts eight minutes and the household waits for just ten.
                if let Some(plea) = self.paper_plea(at) {
                    let ad = Advert { site: at, plea };
                    // Repeating an already printed notice must preserve its issue number.
                    if self.paper.ads.iter().any(|(a, _)| *a == ad) { return; }
                    self.paper.ads.retain(|(a, _)| a.site != at);
                    self.paper.ads.push((ad, 0));
                }
                return;
            }
            _ => return,
        };
        let report = Report { site, story };
        if extra {
            let ad = self.paper_ad();
            if let Some(ad) = ad {
                if let Some((_, posted)) = self.paper.ads.iter_mut().find(|(a, _)| *a == ad) {
                    *posted = self.paper.number.saturating_add(1);
                }
            }
            self.paper.press(Issue {
                day: (self.now / DAY + 1) as u32, lead: Some(report), extra: true,
                people: self.settlers(1), ad, ..Issue::default()
            });
        } else {
            self.paper.offer(report);
        }
    }

    pub(super) fn paper_granted(&mut self, plea: Plea) {
        let ad = Advert { site: self.site, plea };
        let from = self.paper.ads.iter().find(|(a, _)| *a == ad).map_or(0, |(_, i)| *i);
        self.paper.ads.retain(|(a, _)| *a != ad);
        self.paper.offer(Report { site: self.site, story: Story::Festival(plea.what, from) });
    }

    /// Exactly once on the home island. Publication never consumes simulation RNG.
    pub(super) fn paper_minute(&mut self) {
        if self.here != 0 || self.now % DAY != 0 || self.now == 0 {
            return;
        }
        let today = self.settlers(1);
        let change = self.paper.yesterday.as_ref().map_or(0, |(people, _)| i64::from(today) - i64::from(*people));
        let mut market: Vec<_> = goods::ALL.iter().map(|&g| (g, self.paper.sales[g as usize])).filter(|(_, n)| *n > 0).collect();
        market.sort_by_key(|(g, amount)| (core::cmp::Reverse(*amount), *g));
        market.truncate(3);
        self.paper.sales.fill(0);
        let mut reports: Vec<_> = self.paper.headlines.iter().flatten().copied().collect();
        reports.sort_by_key(|r| (core::cmp::Reverse(r.rank()), self.paper.printed[r.site as usize], r.site));
        // One letter at most, from the isle with the most heaps, behind all news.
        reports.extend(self.complaint());
        let mut lead = reports.first().copied();
        if lead.is_none() {
            if let Some((_, made)) = &self.paper.yesterday {
                if let Some((g, n)) = goods::ALL.iter().map(|&g| (g, self.made[g as usize].saturating_sub(made[g as usize])))
                    .filter(|(_, n)| *n > 0).max_by_key(|(_, n)| *n) {
                    lead = Some(Report { site: Site::Home, story: Story::Output(g, n) });
                }
            }
        }
        self.paper.yesterday = Some((today, self.made));
        self.paper.headlines.fill(None);
        let ad = self.paper_ad();
        for (posted, number) in &mut self.paper.ads {
            if Some(*posted) == ad {
                *number = self.paper.number.saturating_add(1);
            }
        }
        self.paper.press(Issue { day: (self.now / DAY + 1) as u32, lead, second: reports.get(1).copied(),
            people: today, change, market, ad, ..Issue::default() });
        self.everywhere(World::print_bundles);
    }

    fn complaint(&self) -> Option<Report> {
        let heaps = |k: usize, isle: &super::sites::Isle| if k == usize::from(self.here) { self.council.heaps.len() } else { isle.council.heaps.len() };
        let (many, core::cmp::Reverse(k)) = self.isles.iter().enumerate().map(|(k, isle)| (heaps(k, isle), core::cmp::Reverse(k))).max()?;
        (many >= COMPLAINT).then(|| Report { site: self.site_of(k as u8), story: Story::Litter(many as u8) })
    }

    pub(super) fn paper_razed(&mut self, n: u16) {
        // Building numbers are reused. The next tenant never inherits the ad.
        if self.plea.is_some_and(|p| p.house == n) {
            self.plea = None;
        }
        if self.feast.is_some_and(|f| f.house == n) {
            self.feast = None;
        }
        self.paper.ads.retain(|(a, _)| a.site != self.site || a.plea.house != n);
        self.bundles.razed(n);
    }
}

fn write_report(out: &mut Vec<u8>, report: Option<Report>) {
    let Some(r) = report else {
        out.push(0);
        return;
    };
    out.push(r.site as u8 + 1);
    match r.story {
        Story::Dawn => out.push(0),
        Story::Research(n) => out.extend([1, n]),
        Story::Colony => out.push(2),
        Story::Flight(m) => out.extend([3, m as u8]),
        Story::Idea => out.push(4),
        Story::Discovery => out.push(5),
        Story::Salvage(g, n) => {
            out.extend([6, g as u8]);
            out.extend(n.to_le_bytes());
        }
        Story::Ship(n) => out.extend([7, n]),
        Story::Gale(n) => out.extend([8, n]),
        Story::Festival(w, n) => {
            out.extend([9, w]);
            out.extend(n.to_le_bytes());
        }
        Story::Output(g, n) => {
            out.extend([10, g as u8]);
            out.extend(n.to_le_bytes());
        }
        Story::Litter(n) => out.extend([11, n]),
    }
}

fn write_ad(out: &mut Vec<u8>, a: Advert) {
    out.extend([a.site as u8, a.plea.what]);
    out.extend(a.plea.house.to_le_bytes());
    out.extend(a.plea.until.to_le_bytes());
}

pub fn encode(p: &Paper) -> Vec<u8> {
    let mut out = alloc::vec![p.column, p.name.len() as u8];
    out.extend(p.name.as_bytes());
    out.push(p.press_on as u8);
    out.extend(p.delivered.to_le_bytes());
    out.extend(p.number.to_le_bytes());
    for r in p.headlines {
        write_report(&mut out, r);
    }
    for n in p.printed {
        out.extend(n.to_le_bytes());
    }
    out.push(goods::COUNT as u8);
    for n in p.sales {
        out.extend(n.to_le_bytes());
    }
    out.push(p.yesterday.is_some() as u8);
    if let Some((people, made)) = p.yesterday {
        out.extend(people.to_le_bytes());
        for n in made {
            out.extend(n.to_le_bytes());
        }
    }
    out.push(p.ads.len() as u8);
    for &(a, number) in &p.ads {
        write_ad(&mut out, a);
        out.extend(number.to_le_bytes());
    }
    for list in [&p.latest, &p.firsts] {
        out.push(list.len() as u8);
        for i in list {
            out.extend(i.number.to_le_bytes());
            out.extend(i.day.to_le_bytes());
            out.push(i.mast.len() as u8);
            out.extend(i.mast.as_bytes());
            out.push(i.extra as u8);
            write_report(&mut out, i.lead);
            write_report(&mut out, i.second);
            out.extend(i.people.to_le_bytes());
            out.extend(i.change.to_le_bytes());
            out.push(i.market.len() as u8);
            for &(g, n) in &i.market {
                out.push(g as u8);
                out.extend(n.to_le_bytes());
            }
            out.push(i.ad.is_some() as u8);
            if let Some(a) = i.ad {
                write_ad(&mut out, a);
            }
        }
    }
    out
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (part, rest) = self.0.split_at_checked(N)?;
        self.0 = rest;
        part.try_into().ok()
    }
    fn byte(&mut self) -> Option<u8> { Some(self.take::<1>()?[0]) }
    fn count(&mut self, max: usize) -> Option<usize> {
        let n = usize::from(self.byte()?);
        (n <= max).then_some(n)
    }
    fn num(&mut self) -> Option<u32> { Some(u32::from_le_bytes(self.take()?)) }
    fn wide(&mut self) -> Option<u64> { Some(u64::from_le_bytes(self.take()?)) }
    fn report(&mut self) -> Option<Option<Report>> {
        let code = self.byte()?;
        if code == 0 {
            return Some(None);
        }
        let site = Site::from(code - 1)?;
        let story = match self.byte()? {
            0 => Story::Dawn,
            1 => Story::Research(research::topic(self.byte()?)? as u8),
            2 => Story::Colony,
            3 => Story::Flight(*space::ALL.get(self.byte()? as usize)?),
            4 => Story::Idea,
            5 => Story::Discovery,
            6 => Story::Salvage(Good::from(self.byte()?)?, u16::from_le_bytes(self.take()?)),
            7 => Story::Ship(ships::Class::from(self.byte()?)? as u8),
            8 => Story::Gale(self.count(3)? as u8),
            9 => Story::Festival(self.count(WISHES.len() - 1)? as u8, self.num()?),
            10 => Story::Output(Good::from(self.byte()?)?, self.wide()?),
            11 => Story::Litter(self.count(super::council::HEAPS)? as u8),
            _ => return None,
        };
        Some(Some(Report { site, story }))
    }
    fn ad(&mut self) -> Option<Advert> {
        let site = Site::from(self.byte()?)?;
        let what = self.count(WISHES.len() - 1)? as u8;
        let house = u16::from_le_bytes(self.take()?);
        let until = self.wide()?;
        Some(Advert { site, plea: Plea { what, house, until } })
    }
    fn title(&mut self) -> Option<String> {
        let len = self.count(80)?;
        let (text, rest) = self.0.split_at_checked(len)?;
        let title = core::str::from_utf8(text).ok()?;
        let clean = ships::clean_name(title);
        if clean != title {
            return None;
        }
        self.0 = rest;
        Some(clean)
    }
    fn issues(&mut self, limit: usize, number: u32) -> Option<Vec<Issue>> {
        let mut list = Vec::new();
        let mut last = 0;
        for _ in 0..self.count(limit)? {
            let mut i = Issue {
                number: self.num()?, day: self.num()?, mast: self.title()?, extra: self.count(1)? != 0,
                lead: self.report()?, second: self.report()?, people: self.num()?,
                change: i64::from_le_bytes(self.take()?), ..Issue::default()
            };
            if i.number <= last || i.number > number || i.day == 0 {
                return None;
            }
            last = i.number;
            for _ in 0..self.count(3)? {
                i.market.push((Good::from(self.byte()?)?, self.wide()?));
            }
            if self.count(1)? != 0 {
                i.ad = Some(self.ad()?);
            }
            list.push(i);
        }
        Some(list)
    }
}

pub fn decode(data: &[u8]) -> Option<Paper> {
    let mut r = Reader(data);
    let mut p = Paper::default();
    p.column = r.count(2)? as u8;
    p.name = r.title()?;
    p.press_on = r.count(1)? != 0;
    p.delivered = r.num()?;
    p.number = r.num()?;
    for slot in &mut p.headlines {
        *slot = r.report()?;
    }
    for n in &mut p.printed {
        *n = r.num()?;
    }
    let count = r.count(goods::COUNT)?;
    for n in &mut p.sales[..count] {
        *n = r.wide()?;
    }
    if r.count(1)? != 0 {
        let people = r.num()?;
        let mut made = [0; goods::COUNT];
        for n in &mut made[..count] {
            *n = r.wide()?;
        }
        p.yesterday = Some((people, made));
    }
    for _ in 0..r.count(sites::COUNT)? {
        p.ads.push((r.ad()?, r.num()?));
    }
    p.latest = r.issues(KEEP, p.number)?;
    p.firsts = r.issues(FIRSTS, p.number)?;
    r.0.is_empty().then_some(p)
}
