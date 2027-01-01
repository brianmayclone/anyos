//! New land of stone and earth. The excavator fills the sky field by field from
//! the shore, as high as the player wants, and the streams that fell there run
//! on across it. What was filled can be taken away again.

use alloc::vec;
use alloc::vec::Vec;

use super::command::OPEN;
use super::earth::{Task, WIDE};
use super::goods::Good;
use super::island::{index, inside, place, Field, Ground, PIECE, SIDE};
use super::kinds::Kind;
use super::land::{corner, BASE, ROW, TOP};
use super::research::Topic;
use super::shore::{filled, stuck, Plot};
use super::world::World;
use super::Refused;

/// What a field takes at the height of the shore.
pub const STONE: u8 = 2;
pub const SOIL: u8 = 1;
/// What it weighs.
pub const TONS: i32 = 1;

/// Land that is being filled.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Fill {
    /// From the shore outwards, the first one is worked on.
    pub plots: Vec<Plot>,
    /// How high their corners shall be.
    pub corners: Vec<(u16, u8)>,
    /// Height of the shore. Steps from there cost spoil.
    pub shore: u8,
    /// Loads that lie in the first field already.
    pub spent: u8,
    /// Smallest yard that can shape this order, even if that yard is sold.
    pub required: u8,
    /// Stone, spoil and soil unloaded at the site, not yet put in the field.
    pub delivered: [u16; 3],
    pub trucks: Vec<super::haul::Truck>,
}

/// What filling would mean.
pub struct Plan {
    pub fill: Fill,
    /// The height it gets, after all limits.
    pub level: u8,
    /// Tons the isle carries with everything that is ordered, and may carry.
    pub tons: [i32; 2],
}

/// The corners of a field.
fn ends(i: usize) -> [usize; 4] {
    let [x, y] = place(i);
    [corner(x, y), corner(x + 1, y), corner(x + 1, y + 1), corner(x, y + 1)]
}
fn beside(i: usize) -> [[i32; 2]; 4] {
    let [x, y] = place(i);
    [0, 1, 2, 3].map(|s| World::neighbour(x, y, s))
}
fn area(from: [i32; 2], to: [i32; 2]) -> impl Iterator<Item = [i32; 2]> {
    let to = [0, 1].map(|k| to[k].clamp(from[k] - WIDE + 1, from[k] + WIDE - 1));
    (from[1].min(to[1])..=from[1].max(to[1])).flat_map(move |y| (from[0].min(to[0])..=from[0].max(to[0])).map(move |x| [x, y]))
}

impl Fill {
    fn goal(&self, c: usize) -> u8 {
        self.corners.iter().find(|g| usize::from(g.0) == c).map_or(BASE, |g| g.1)
    }
    /// Loads of stone, spoil and soil for one of its fields, in this order.
    pub fn bill(&self, plot: &Plot) -> [(Good, u8); 3] {
        let sum: u32 = ends(usize::from(plot.0)).iter().map(|c| u32::from(self.goal(*c).abs_diff(self.shore))).sum();
        [(Good::Stone, STONE), (Good::Spoil, ((sum + 2) / 4) as u8), (Good::Soil, SOIL)]
    }
    fn loads(&self, plot: &Plot) -> u8 {
        self.bill(plot).iter().map(|b| b.1).sum()
    }
    /// What the next load is.
    pub fn next(&self) -> Option<Good> {
        let mut n = self.spent;
        self.bill(self.plots.first()?).into_iter().find(|b| { let here = n < b.1; n = n.saturating_sub(b.1); here }).map(|b| b.0)
    }
    /// What all of it still takes.
    pub fn needs(&self) -> [(Good, u32); 3] {
        let mut all = [(Good::Stone, 0), (Good::Spoil, 0), (Good::Soil, 0)];
        for p in &self.plots {
            self.bill(p).iter().zip(&mut all).for_each(|(b, a)| a.1 += u32::from(b.1));
        }
        let mut n = u32::from(self.spent);
        for a in &mut all {
            // Only the first field has got something, and that in the same order.
            let first = self.plots.first().map_or(0, |p| self.bill(p).iter().find(|b| b.0 == a.0).map_or(0, |b| u32::from(b.1)));
            let there = n.min(first);
            (a.1, n) = (a.1 - there, n - there);
        }
        all
    }
    pub fn steps(&self) -> u32 {
        // The last stroke lays all the spoil and the soil. Older files
        // may have put part of the spoil in the field already.
        self.plots.len() as u32 * u32::from(STONE + SOIL) - u32::from(self.spent.min(STONE))
    }
    /// Whether a file tells the truth about it.
    pub(super) fn sound(&self) -> bool {
        self.plots.first().is_some_and(|p| self.spent < self.loads(p))
    }
}

impl World {
    /// Every field that will be filled by what is ordered.
    fn ordered(&self) -> impl Iterator<Item = (&Fill, Plot)> {
        self.digs.iter().filter_map(|d| if let Task::Fill(f) = &d.task { Some(f) } else { None }).flat_map(|f| f.plots.iter().map(move |p| (f, *p)))
    }
    /// The height of a corner that new land has to join, if there is ground.
    fn shore_at(&self, c: usize) -> Option<u8> {
        let (x, y) = (c as i32 % ROW, c as i32 / ROW);
        let fields = [[x - 1, y - 1], [x, y - 1], [x - 1, y], [x, y]].map(|[a, b]| self.field(a, b));
        if fields.iter().any(grown) {
            return Some(self.land[c]);
        }
        fields.iter().filter(|f| f.ground == Ground::Deck).map(|f| f.level).max()
    }
    fn attached(&self, i: usize) -> bool {
        beside(i).into_iter().any(|[x, y]| self.field(x, y).ground != Ground::Sky)
    }
    fn fillable(&self, [x, y]: [i32; 2]) -> bool {
        // The rim of the map stays free, so everything has an edge.
        (PIECE..SIDE - PIECE).contains(&x) && (PIECE..SIDE - PIECE).contains(&y) && self.field(x, y).ground == Ground::Sky && self.room_below(x, y) >= OPEN
    }

    /// What filling the sky between two fields would mean, so many steps above
    /// the shore.
    pub fn reclaiming(&self, from: [i32; 2], to: [i32; 2], rise: i8) -> Result<Plan, Refused> {
        if !self.knows(Topic::Reclaim) {
            return Err(Refused::Unknown);
        }
        let ordered: Vec<Plot> = self.ordered().map(|o| o.1).collect();
        let mut open = vec![false; self.fields.len()];
        for [x, y] in area(from, to).filter(|p| self.fillable(*p)) {
            open[index(x, y)] = true;
        }
        ordered.iter().for_each(|p| open[usize::from(p.0)] = false);
        if !open.contains(&true) {
            return Err(Refused::Taken);
        }
        // From the shore outwards.
        let mut list: Vec<usize> = (0..open.len()).filter(|i| open[*i] && self.attached(*i)).collect();
        if list.is_empty() {
            return Err(Refused::Apart);
        }
        let first = list.len();
        list.iter().for_each(|i| open[*i] = false);
        let mut at = 0;
        while let Some(i) = list.get(at).copied() {
            at += 1;
            for [x, y] in beside(i) {
                if inside(x, y) && core::mem::take(&mut open[index(x, y)]) {
                    list.push(index(x, y));
                }
            }
        }

        let mut corners: Vec<usize> = list.iter().flat_map(|i| ends(*i)).collect();
        corners.sort_unstable();
        corners.dedup();
        let mut votes = [0u16; TOP as usize + 1];
        for level in list[..first].iter().flat_map(|i| ends(*i)).filter_map(|c| self.shore_at(c)) {
            votes[usize::from(level.min(TOP))] += 1;
        }
        let shore = (0..=TOP).rev().max_by_key(|l| votes[usize::from(*l)]).unwrap_or(BASE);
        let fixed: Vec<(usize, i32)> = corners.iter().filter_map(|c| {
            let planned = || self.ordered().find(|(_, p)| ends(usize::from(p.0)).contains(c)).map(|(f, _)| f.goal(*c));
            Some((*c, i32::from(self.shore_at(*c).or_else(planned)?)))
        }).collect();
        let bound = |v: u8, pick: fn(i32, i32) -> i32| fixed.iter().fold(i32::from(v), |a, f| pick(a, f.1));
        let machine = super::haul::spec(self.digger_level());
        let (least, most) = (bound(BASE - machine.depth, i32::min), bound(BASE + machine.rise, i32::max));
        let level = (i32::from(shore) + i32::from(rise)).clamp(least, most);
        // One step a field at most, so that one gets up there.
        let heights = corners.iter().map(|c| {
            let far = |d: usize| { let (row, a, b) = (ROW as usize, *c, d); (a % row).abs_diff(b % row).max((a / row).abs_diff(b / row)) as i32 };
            let (mut low, mut high) = (0, i32::from(TOP));
            for (d, h) in &fixed {
                if d == c {
                    return (*c as u16, *h as u8);
                }
                (low, high) = (low.max(h - far(*d)), high.min(h + far(*d)));
            }
            (*c as u16, if low > high { (low + high) / 2 } else { level.clamp(low, high) } as u8)
        }).collect();

        let required = (1..=4).find(|&n| {
            let m = super::haul::spec(n);
            (bound(BASE - m.depth, i32::min)..=bound(BASE + m.rise, i32::max)).contains(&level)
        }).unwrap_or(4);
        let mut fill = Fill { plots: list.iter().map(|i| (*i as u16, None)).collect(), corners: heights, shore, required, ..Fill::default() };
        self.lead_on(&mut fill, &ordered)?;
        let all: Vec<Plot> = ordered.iter().chain(&fill.plots).copied().collect();
        self.berths(&filled(&self.fields, &all))?;
        let tons = [self.weight().0 + all.len() as i32 * TONS, self.may_carry(Kind::Boiler)];
        Ok(Plan { fill, level: level as u8, tons })
    }

    /// Give streams that end here a bed through the new land to its rim.
    fn lead_on(&self, fill: &mut Fill, ordered: &[Plot]) -> Result<(), Refused> {
        let bare = filled(&self.fields, ordered);
        let before = stuck(&bare);
        let mut after = filled(&bare, &fill.plots);
        loop {
            let held: Vec<usize> = stuck(&after).into_iter().filter(|i| !before.contains(i)).collect();
            if held.is_empty() {
                return Ok(());
            }
            let free = |i: usize, after: &[Field]| after[i].ground == Ground::Deck && bare[i].ground == Ground::Sky;
            let way = held.iter().find_map(|mouth| {
                // The shortest way to the sky.
                let mut back = vec![usize::MAX; after.len()];
                let (mut list, mut at) = (vec![*mouth], 0);
                back[*mouth] = *mouth;
                while let Some(i) = list.get(at).copied() {
                    at += 1;
                    if i != *mouth && beside(i).into_iter().any(|[x, y]| !inside(x, y) || after[index(x, y)].ground == Ground::Sky) {
                        let mut way = vec![i];
                        while back[way[way.len() - 1]] != *mouth {
                            way.push(back[way[way.len() - 1]]);
                        }
                        way.reverse();
                        return Some((*mouth, way));
                    }
                    for [x, y] in beside(i).into_iter().filter(|[x, y]| inside(*x, *y)) {
                        let k = index(x, y);
                        if back[k] == usize::MAX && free(k, &after) {
                            back[k] = i;
                            list.push(k);
                        }
                    }
                }
                None
            });
            let (mouth, way) = way.ok_or(Refused::Falls)?;
            let mut level = after[mouth].level;
            for i in way {
                level = ends(i).iter().fold(level, |l, c| l.min(fill.goal(*c)));
                (after[i].ground, after[i].level) = (Ground::Water, level);
                if let Some(p) = fill.plots.iter_mut().find(|p| usize::from(p.0) == i) {
                    p.1 = Some(level);
                }
            }
        }
    }

    pub(super) fn reclaim(&mut self, from: [i32; 2], to: [i32; 2], rise: i8) -> Result<(), Refused> {
        let plan = self.reclaiming(from, to, rise)?;
        if plan.tons[0] > plan.tons[1] {
            return Err(Refused::Weight);
        }
        let whole = plan.fill.steps();
        self.order(Task::Fill(plan.fill), whole)
    }

    /// Which field of this job is next: the one that was begun, or the first
    /// one at the shore.
    fn next_plot(&self, fill: &Fill) -> Option<usize> {
        if fill.spent > 0 { Some(0) } else { fill.plots.iter().position(|p| self.attached(usize::from(p.0))) }
    }
    /// The field to work on and the good for it, whether it is there or not.
    pub(super) fn next_load(&self, fill: &Fill) -> Option<(u16, Good)> {
        let p = fill.plots[self.next_plot(fill)?];
        Some((p.0, if fill.spent > 0 { fill.next()? } else { Good::Stone }))
    }
    /// Whether one stroke can be made with what is lying at the site.
    /// The bucket places the two stones separately, then caps the field.
    pub(super) fn waiting_for(&self, fill: &Fill) -> Option<Good> {
        if fill.spent < STONE {
            return (fill.delivered[0] == 0).then_some(Good::Stone);
        }
        let spoil = fill.bill(fill.plots.first()?)[1].1.saturating_sub(fill.spent - STONE);
        if fill.delivered[1] < u16::from(spoil) { return Some(Good::Spoil); }
        (fill.delivered[2] == 0).then_some(Good::Soil)
    }
    /// One step goes into the sky. Returns whether a stream found a new way.
    pub(super) fn fill_up(&mut self, fill: &mut Fill) -> bool {
        let Some(k) = self.next_plot(fill) else { return false };
        fill.plots[..=k].rotate_right(1);
        let plot = fill.plots[0];
        if fill.spent < STONE {
            fill.delivered[0] -= 1;
            fill.spent += 1;
            return false;
        }
        let loads = fill.loads(&plot);
        fill.delivered[1] -= u16::from(loads - SOIL - fill.spent);
        fill.delivered[2] -= u16::from(SOIL);
        fill.spent = loads;
        if self.stays_open(&[plot]).is_err() {
            // Somebody built a dock here in the meantime.
            self.refund_plot(fill);
            fill.plots.remove(0);
            self.trim_loads(fill);
            return false;
        }
        let i = usize::from(plot.0);
        for c in ends(i) {
            let (x, y) = (c as i32 % ROW, c as i32 / ROW);
            if ![[x - 1, y - 1], [x, y - 1], [x - 1, y], [x, y]].into_iter().any(|[a, b]| grown(&self.field(a, b))) {
                self.land[c] = fill.goal(c);
            }
        }
        self.fields[i] = Field { ground: Ground::Rock, made: true, ..Field::default() };
        if let Some(level) = plot.1 {
            self.wet(i, level);
        }
        fill.plots.remove(0);
        fill.spent = 0;
        plot.1.is_some()
    }
    /// What lies in a field that will not be finished comes back.
    pub(super) fn take_back(&mut self, fill: &mut Fill) {
        self.refund_plot(fill);
        fill.plots.clear();
        self.trim_loads(fill);
    }
    fn refund_plot(&mut self, fill: &mut Fill) {
        while fill.spent > 0 {
            fill.spent -= 1;
            if let Some(good) = fill.next() {
                self.stock[good as usize] += 1;
            }
        }
    }
    /// Forget fields where something else came to be, or that nothing leads to
    /// any more. Returns whether something is left to do.
    pub(super) fn tidy_fill(&mut self, fill: &mut Fill) -> bool {
        let mut open = vec![false; self.fields.len()];
        for p in &fill.plots {
            let i = usize::from(p.0);
            open[i] = self.fillable(place(i));
        }
        let mut list: Vec<usize> = fill.plots.iter().map(|p| usize::from(p.0)).filter(|i| open[*i] && self.attached(*i)).collect();
        let mut kept = vec![false; self.fields.len()];
        list.iter().for_each(|i| kept[*i] = true);
        while let Some(i) = list.pop() {
            for [x, y] in beside(i) {
                if inside(x, y) && open[index(x, y)] && !kept[index(x, y)] {
                    kept[index(x, y)] = true;
                    list.push(index(x, y));
                }
            }
        }
        if fill.plots.first().is_some_and(|p| !kept[usize::from(p.0)]) {
            self.refund_plot(fill);
        }
        let before = fill.plots.len();
        fill.plots.retain(|p| kept[usize::from(p.0)]);
        if fill.plots.len() != before || fill.plots.is_empty() {
            self.trim_loads(fill);
        }
        !fill.plots.is_empty()
    }

    /// Fields of new land between these two that can be taken away: free ones,
    /// from the rim inwards, as long as the isle does not fall apart.
    pub fn stripping(&self, from: [i32; 2], to: [i32; 2]) -> Vec<[i32; 2]> {
        let mills = |i: usize| beside(i).into_iter().any(|[x, y]| self.field(x, y).building.checked_sub(1).and_then(|n| self.building(n)).is_some_and(|b| b.kind.spec().stream));
        let mut left: Vec<[i32; 2]> = area(from, to).filter(|[x, y]| {
            let f = self.field(*x, *y);
            let i = index((*x).clamp(0, SIDE - 1), (*y).clamp(0, SIDE - 1));
            f.made && (self.dry(i) || (f.ground == Ground::Water && f.top == super::island::Top::Free && f.above == 0 && !self.settled(i) && !mills(i)))
        }).collect();
        let mut gone = vec![false; self.fields.len()];
        let mut list = Vec::new();
        loop {
            let before = list.len();
            left.retain(|[x, y]| {
                let solid = |a: i32, b: i32| self.field(a, b).ground != Ground::Sky && !gone[index(a, b)];
                // The eight fields around it, one after the other.
                let ring = [[1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0], [-1, -1], [0, -1], [1, -1]].map(|[a, b]| solid(x + a, y + b));
                let sides = [0, 2, 4, 6].into_iter().filter(|k| ring[*k]).count();
                // Two neighbours hold together if the field at the corner is there.
                let held = [0, 2, 4, 6].into_iter().filter(|k| ring[*k] && ring[*k + 1] && ring[(*k + 2) % 8]).count();
                if sides == 4 || sides > held + 1 {
                    return true;
                }
                gone[index(*x, *y)] = true;
                list.push([*x, *y]);
                false
            });
            if list.len() == before {
                return list;
            }
        }
    }
    pub(super) fn strip(&mut self, from: [i32; 2], to: [i32; 2]) -> Result<(), Refused> {
        let list = self.stripping(from, to);
        if list.is_empty() {
            return Err(Refused::Native);
        }
        for [x, y] in list {
            self.fields[index(x, y)] = Field::default();
            self.stock[Good::Stone as usize] += i32::from(STONE);
            self.stock[Good::Soil as usize] += i32::from(SOIL);
        }
        self.tidy_digs();
        self.lay_out();
        Ok(())
    }
}

/// Ground whose corners have a height already.
fn grown(f: &Field) -> bool {
    matches!(f.ground, Ground::Rock | Ground::Water) || f.posts
}
