//! Ways that do not follow the ground: the inclined lift over rock, the
//! viaduct over valleys and the tunnel below a hill. For the carts they are
//! all the same, a straight piece of road between two fields.

use alloc::vec::Vec;

use super::carts::PACE;
use super::earth::Task;
use super::command::OPEN;
use super::goods::Good;
use super::island::{index, inside, place, Ground, Top, AROUND, PYLON, STATION};
use super::land::{high, Lie};
use super::research::Topic;
use super::world::World;
use super::Refused;

/// Steps of rock above a tunnel that carry whatever is built there.
const ROOF: i32 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Span {
    Lift,
    Viaduct,
    Tunnel,
}
pub const SPANS: [Span; 3] = [Span::Lift, Span::Viaduct, Span::Tunnel];

/// Both ends are fields of road, what lies between belongs to the link.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Link {
    pub span: Span,
    pub from: u16,
    pub to: u16,
}

impl Span {
    /// Fields between the ends at most.
    pub fn long(self) -> i32 {
        match self { Span::Lift => 12, Span::Viaduct => 16, Span::Tunnel => 20 }
    }
    pub fn topic(self) -> Topic {
        match self { Span::Lift => Topic::Lifts, Span::Viaduct => Topic::Bridges, Span::Tunnel => Topic::Mining }
    }
    /// For so many fields between the ends.
    pub fn price(self, n: i32) -> (i64, Vec<(Good, u16)>) {
        let (c, k) = (i64::from(n), n as u16);
        match self {
            Span::Lift => (200 + 20 * c, alloc::vec![(Good::Steel, 8 + 2 * k), (Good::Gear, 4)]),
            Span::Viaduct => (30 * c, alloc::vec![(Good::Steel, 3 * k), (Good::Brass, k)]),
            Span::Tunnel => (30 * c, alloc::vec![(Good::Steel, 2 * k)]),
        }
    }
    /// Milliseconds for one field, and for getting on and off.
    pub fn pace(self) -> (u64, u64) {
        match self { Span::Lift => (400, 1600), _ => (PACE, 0) }
    }
}

/// The fields between two that lie in one line, and the side one goes to.
pub fn between(from: [i32; 2], to: [i32; 2]) -> Option<(Vec<[i32; 2]>, u8)> {
    let d = [to[0] - from[0], to[1] - from[1]];
    if (d[0] == 0) == (d[1] == 0) {
        return None;
    }
    let step = d.map(i32::signum);
    let side = AROUND.iter().position(|a| *a == step)? as u8;
    Some(((1..d[0].abs() + d[1].abs()).map(|i| [from[0] + step[0] * i, from[1] + step[1] * i]).collect(), side))
}

impl Link {
    pub fn ends(&self) -> [[i32; 2]; 2] {
        [place(usize::from(self.from)), place(usize::from(self.to))]
    }
    pub fn inner(&self) -> Vec<[i32; 2]> {
        let [a, b] = self.ends();
        between(a, b).map_or(Vec::new(), |b| b.0)
    }
    pub fn covers(&self, i: usize) -> bool {
        let ([a, b], [x, y]) = (self.ends(), place(i));
        (a[0] == b[0] && x == a[0] && (y - a[1]).signum() == (b[1] - y).signum() && y != a[1] && y != b[1]) || (a[1] == b[1] && y == a[1] && (x - a[0]).signum() == (b[0] - x).signum() && x != a[0] && x != b[0])
    }
}

impl World {
    /// The link over, through or on this field, not at its ends.
    pub fn link_over(&self, i: usize) -> Option<&Link> {
        self.links.iter().find(|l| l.covers(i))
    }
    /// Whether something of a link stands or lies on this field.
    pub fn overbuilt(&self, x: i32, y: i32) -> bool {
        self.links.iter().any(|l| l.covers(index(x, y)) && (l.span != Span::Tunnel || !self.deep(l, [x, y])))
    }
    /// Whether a link begins on this road and leads to this side.
    pub fn departs(&self, x: i32, y: i32, side: u8) -> bool {
        let next = World::neighbour(x, y, side);
        self.links.iter().any(|l| l.ends().contains(&[x, y]) && inside(next[0], next[1]) && l.covers(index(next[0], next[1])))
    }
    /// Whether the ground here belongs to a link and must stay as it is.
    pub(super) fn settled(&self, i: usize) -> bool {
        self.links.iter().any(|l| l.covers(i) || usize::from(l.from) == i || usize::from(l.to) == i)
    }
    /// Level of the way of a link at one of its edges, times its length.
    fn deck_at(&self, link: &Link, k: i32, n: i32) -> i32 {
        let [a, b] = link.ends().map(|[x, y]| i32::from(self.corners(x, y)[0]));
        a * n + (b - a) * k
    }
    /// Steps from the ground up to the way of a link, at the lowest place of
    /// this field, or with `down` from the way up to the ground above it.
    fn air(&self, link: &Link, [x, y]: [i32; 2], down: bool) -> i32 {
        let [a, b] = link.ends();
        let Some((inner, side)) = between(a, b) else { return 0 };
        let n = inner.len() as i32;
        let k = inner.iter().position(|p| *p == [x, y]).unwrap_or(0) as i32;
        if self.field(x, y).ground == Ground::Sky {
            return if down { -OPEN } else { OPEN };
        }
        [(k, side + 2), (k + 1, side)].into_iter().map(|(k, side)| {
            let (way, rim) = (self.deck_at(link, k, n), self.rim(x, y, side).map(|c| i32::from(c) * n));
            if down { rim[0].min(rim[1]) - way } else { way - rim[0].max(rim[1]) }.div_euclid(n)
        }).min().unwrap_or(0)
    }
    /// Whether a tunnel is so deep here that anything may stand on top.
    pub fn deep(&self, link: &Link, at: [i32; 2]) -> bool {
        self.air(link, at, true) >= ROOF
    }

    pub fn can_span(&self, span: Span, from: [i32; 2], to: [i32; 2]) -> Result<(), Refused> {
        if !self.knows(span.topic()) {
            return Err(Refused::Unknown);
        }
        let (inner, _) = between(from, to).ok_or(Refused::Straight)?;
        let n = inner.len() as i32;
        if n < 1 || n > span.long() {
            return Err(if n < 1 { Refused::Straight } else { Refused::Long });
        }
        let mut ends = [0; 2];
        for (k, [x, y]) in [from, to].into_iter().enumerate() {
            let f = self.field(x, y);
            if !inside(x, y) || !matches!(f.ground, Ground::Rock | Ground::Deck) {
                return Err(Refused::Sky);
            }
            if f.building > 0 || f.above & (PYLON | STATION) != 0 || !matches!(f.top, Top::Free | Top::Road | Top::Crossing) || self.link_over(index(x, y)).is_some_and(|l| l.span != Span::Tunnel) {
                return Err(Refused::Taken);
            }
            if self.lie(x, y) != Lie::Flat {
                return Err(Refused::Slope);
            }
            ends[k] = i32::from(self.corners(x, y)[0]);
        }
        if span != Span::Lift && (ends[1] - ends[0]).abs() > n {
            return Err(Refused::Steep);
        }
        let link = Link { span, from: index(from[0], from[1]) as u16, to: index(to[0], to[1]) as u16 };
        let mut deep = false;
        for [x, y] in inner {
            let (f, i) = (self.field(x, y), index(x, y));
            if self.links.iter().any(|l| l.covers(i) || (span != Span::Tunnel && (usize::from(l.from) == i || usize::from(l.to) == i))) {
                return Err(Refused::Taken);
            }
            let free = f.building == 0 && f.top == Top::Free && f.above == 0;
            match span {
                Span::Lift if f.ground != Ground::Rock => return Err(Refused::Sky),
                Span::Lift if !free => return Err(Refused::Taken),
                Span::Lift => {}
                Span::Viaduct => {
                    if f.building > 0 || f.above & (PYLON | STATION) != 0 {
                        return Err(Refused::Taken);
                    }
                    let need = if f.above != 0 || f.top.rail() { 3 } else if f.top != Top::Free { 2 } else { 0 };
                    if self.air(&link, [x, y], false) < need {
                        return Err(Refused::Low);
                    }
                }
                Span::Tunnel => {
                    let gap = self.air(&link, [x, y], true);
                    if f.ground != Ground::Rock || gap < 0 {
                        return Err(Refused::Bare);
                    }
                    if gap < ROOF && !free {
                        return Err(Refused::Taken);
                    }
                    deep |= gap >= ROOF;
                }
            }
        }
        if span == Span::Tunnel && !deep {
            return Err(Refused::Bare);
        }
        Ok(())
    }

    pub(super) fn span(&mut self, span: Span, from: [i32; 2], to: [i32; 2]) -> Result<(), Refused> {
        self.can_span(span, from, to)?;
        let n = (to[0] - from[0]).abs() + (to[1] - from[1]).abs() - 1;
        let link = Link { span, from: index(from[0], from[1]) as u16, to: index(to[0], to[1]) as u16 };
        if span == Span::Tunnel {
            self.has_machine(super::Kind::Miller)?;
        }
        let bare = [link.from, link.to].iter().filter(|i| self.fields[usize::from(**i)].top == Top::Free).count() as i64;
        let (crowns, goods) = span.price(n);
        self.pay(crowns + bare, &goods)?;
        for i in [link.from, link.to] {
            self.fields[usize::from(i)].top = Top::Road;
        }
        if span == Span::Tunnel {
            let steps = 2 * n as u16;
            if let Err(e) = self.order(Task::Tunnel(link, steps), u32::from(steps)) {
                self.refund_link(&link);
                return Err(e);
            }
            return Ok(());
        }
        self.links.push(link);
        self.lay_out();
        Ok(())
    }
    pub(super) fn refund_link(&mut self, link: &Link) {
        let (crowns, goods) = link.span.price(link.inner().len() as i32);
        self.crowns += crowns;
        for (good, n) in goods {
            self.stock[good as usize] += i32::from(n);
        }
    }
    /// Take away a lift or a viaduct that leads over this field.
    pub(super) fn cut_span(&mut self, i: usize) -> bool {
        let Some(n) = self.links.iter().position(|l| l.span != Span::Tunnel && l.covers(i)) else { return false };
        self.cut(n);
        true
    }
    /// Steps between the ground here and whatever leads over it.
    pub(super) fn room_below(&self, x: i32, y: i32) -> i32 {
        if self.links.is_empty() || !inside(x, y) {
            return OPEN;
        }
        match self.link_over(index(x, y)) {
            Some(l) if l.span == Span::Lift => 0,
            Some(l) if l.span == Span::Viaduct => self.air(l, [x, y], false),
            Some(l) if !self.deep(l, [x, y]) => 0,
            _ => OPEN,
        }
    }
    /// Take away the last link that ends here.
    pub(super) fn cut_link(&mut self, i: usize) -> bool {
        let Some(n) = self.links.iter().rposition(|l| usize::from(l.from) == i || usize::from(l.to) == i) else { return false };
        self.cut(n);
        true
    }
    fn cut(&mut self, n: usize) {
        let link = self.links.remove(n);
        self.refund_link(&link);
        self.lay_out();
    }

    /// Where links lead from here: the other end, and how far it is.
    /// What it costs is counted in fields of road.
    pub(super) fn bridges(&self, i: usize) -> impl Iterator<Item = (usize, u16)> + '_ {
        self.links.iter().filter_map(move |l| {
            let (a, b) = (usize::from(l.from), usize::from(l.to));
            let far = if a == i { b } else if b == i { a } else { return None };
            let [p, q] = l.ends();
            let inner = (p[0] - q[0]).abs() + (p[1] - q[1]).abs() - 1;
            let (field, ride) = l.span.pace();
            Some((far, ((inner as u64 * field + ride) / PACE) as u16 + 1))
        })
    }
    /// The link each field of a way lies on, `None` where one is on the ground.
    pub fn on_links(&self, way: &[[i32; 2]]) -> Vec<Option<Link>> {
        let mut list = alloc::vec![None; way.len()];
        for link in &self.links {
            let ([a, b], inner) = (link.ends(), link.inner());
            let back: Vec<[i32; 2]> = inner.iter().rev().copied().collect();
            for i in 0..way.len().saturating_sub(inner.len() + 1) {
                let last = i + inner.len() + 1;
                let goes = |from, to, inner: &[[i32; 2]]| way[i] == from && way[last] == to && way[i + 1..last] == *inner;
                if goes(a, b, &inner) || goes(b, a, &back) {
                    list[i + 1..last].fill(Some(*link));
                }
            }
        }
        list
    }
    /// Height of a link in the picture above this place.
    pub fn link_height(&self, link: &Link, x: f32, z: f32) -> f32 {
        let [a, b] = link.ends();
        let Some((inner, side)) = between(a, b) else { return 0.0 };
        let n = inner.len() as f32;
        let far = (if a[0] == b[0] { (z - a[1] as f32 - 0.5).abs() } else { (x - a[0] as f32 - 0.5).abs() } - 0.5).clamp(0.0, n);
        if link.span != Span::Lift {
            let [p, q] = [a, b].map(|[x, y]| high(self.corners(x, y)[0]));
            return p + (q - p) * far / n;
        }
        // Rails lie on the ground, from the middle of one rim to the next.
        let k = (far as usize).min(inner.len() - 1);
        let [x, y] = inner[k];
        let rim = |side: u8| { let [a, b] = self.rim(x, y, side); high(a.max(b)) };
        let (p, q) = (rim(side + 2), rim(side));
        p + (q - p) * (far - k as f32)
    }
    /// What one stands on here, the ground or a link, whichever is nearer to
    /// the height `y`.
    pub fn surface(&self, x: f32, y: f32, z: f32) -> f32 {
        let ground = self.height_at(x, z);
        let (a, b) = (crate::math::floor(x) as i32, crate::math::floor(z) as i32);
        if self.links.is_empty() || !inside(a, b) {
            return ground;
        }
        let link = self.link_over(index(a, b)).map(|l| self.link_height(l, x, z));
        link.filter(|h| (h - y).abs() < (ground - y).abs()).unwrap_or(ground)
    }
}
