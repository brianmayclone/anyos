//! Restore the island's natural hills around the streets cut for its town.
//! A service road climbs to a power station on a shelf above the houses.
use super::ground::lot;
use super::works::Bay;
use super::{must, Command, Kind, Site, World, M};
use libanysky::math::noise;
use libanysky::rules::island::{index, inside, place, Ground, Top, AROUND, CABLE, SIDE};
use libanysky::rules::land::{corner, BASE, ROW};
use libanysky::rules::relief;

fn corners([x, y]: [i32; 2]) -> [usize; 4] {
    [corner(x, y), corner(x + 1, y), corner(x + 1, y + 1), corner(x, y + 1)]
}

/// Reserve an approach to every quay, catcher and river mouth. Work back
/// along the shortest path through the original sky to the island's edge.
fn approaches(w: &World) -> Vec<bool> {
    let mut previous = vec![None; w.fields.len()];
    let mut queue = std::collections::VecDeque::new();
    for (i, f) in w.fields.iter().enumerate() {
        let [x, y] = place(i);
        if f.ground == Ground::Sky && (x == 0 || y == 0 || x == SIDE - 1 || y == SIDE - 1) {
            previous[i] = Some(i);
            queue.push_back(i);
        }
    }
    while let Some(i) = queue.pop_front() {
        let [x, y] = place(i);
        for [dx, dy] in AROUND {
            let (a, b) = (x + dx, y + dy);
            if !inside(a, b) { continue; }
            let j = index(a, b);
            if w.fields[j].ground == Ground::Sky && previous[j].is_none() {
                previous[j] = Some(i);
                queue.push_back(j);
            }
        }
    }
    let mut keep = vec![false; w.fields.len()];
    for (i, field) in w.fields.iter().enumerate() {
        let edge = field.building.checked_sub(1).and_then(|n| w.building(n)).is_some_and(|b| b.kind.spec().edge);
        if !edge && field.ground != Ground::Water { continue; }
        let [x, y] = place(i);
        for [dx, dy] in AROUND {
            let mut j = index(x + dx, y + dy);
            while let Some(next) = previous[j] {
                if keep[j] { break; }
                keep[j] = true;
                j = next;
            }
        }
    }
    keep
}

fn foothills(w: &mut World, keep: &[bool]) {
    let seed = w.seed ^ (w.site as u32) << 8;
    let radius = 29.0;
    for y in 2..SIDE - 2 {
        for x in 2..SIDE - 2 {
            let i = index(x, y);
            if w.fields[i].ground != Ground::Sky || keep[i] || Bay::of(w.site).is_some_and(|b| b.covers(x, y)) { continue; }
            if w.site == Site::Spring && x < 16 && y == 25 { continue; }
            if x >= M + 10 && (M - 5..=M + 8).contains(&y) { continue; }
            let (u, v) = (x as f32 + 0.5, y as f32 + 0.5);
            let edge = radius + 6.0 * (noise(u * 0.16, v * 0.16, seed) - 0.5);
            if (u - M as f32).hypot(v - M as f32) < edge {
                w.fields[index(x, y)].ground = Ground::Rock;
            }
        }
    }
}

struct Trail {
    start: [i32; 2],
    side: u8,
    bank: i32,
}

impl Trail {
    fn at(&self, distance: i32, offset: i32) -> [i32; 2] {
        let [dx, dy] = AROUND[self.side as usize];
        [self.start[0] + dx * distance - dy * self.bank * offset, self.start[1] + dy * distance + dx * self.bank * offset]
    }

    /// The way has a level start, four ramps separated by landings and
    /// a flat yard. Leave space for a player's building opposite the turbine.
    fn open(&self, w: &World, keep: &[bool]) -> bool {
        (1..=10).all(|d| {
            let width = if d >= 7 { 2 } else if d >= 3 { 1 } else { 0 };
            (-width..=width).all(|s| {
                let [x, y] = self.at(d, s);
                if !(2..SIDE - 2).contains(&x) || !(2..SIDE - 2).contains(&y) { return false; }
                let f = w.field(x, y);
                f.building == 0 && w.link_over(index(x, y)).is_none() && f.above == 0 && f.top == Top::Free
                    && matches!(f.ground, Ground::Rock | Ground::Sky) && !keep[index(x, y)]
            })
        })
    }

    fn find(w: &World, natural: &[u8], keep: &[bool]) -> Option<Trail> {
        let mut best = None;
        for (i, f) in w.fields.iter().enumerate() {
            if !f.top.road() || f.above & CABLE == 0 || f.ground != Ground::Rock { continue; }
            let [x, y] = place(i);
            if w.corners(x, y) != [BASE; 4] { continue; }
            for side in 0..4 {
                for bank in [-1, 1] {
                    let trail = Trail { start: [x, y], side, bank };
                    if !trail.open(w, keep) { continue; }
                    let [a, b] = trail.at(9, 1);
                    let height = i32::from(natural[corner(a, b)]);
                    let distance = (a - M).abs().max((b - M).abs());
                    let score = height * 2 - (distance - 22).abs() * 3;
                    if best.as_ref().is_none_or(|(s, _)| score > *s) {
                        best = Some((score, trail));
                    }
                }
            }
        }
        best.map(|b: (i32, Trail)| b.1)
    }

    fn grade(&self, w: &mut World, fixed: &mut [bool]) {
        for d in 1..=10 {
            let width = if d >= 9 { 2 } else { 0 };
            for offset in -width..=width {
                let [x, y] = self.at(d, offset);
                w.fields[index(x, y)].ground = Ground::Rock;
                for c in corners([x, y]) {
                    let [a, b] = [(c as i32) % ROW, (c as i32) / ROW];
                    let [dx, dy] = AROUND[self.side as usize];
                    let exit = (a - x) * dx + (b - y) * dy + dx.min(0).abs() + dy.min(0).abs();
                    w.land[c] = BASE + ((d - 1 + exit) / 2).min(4) as u8;
                    fixed[c] = true;
                }
            }
        }
    }

    fn build(&self, w: &mut World) {
        for d in 1..=9 {
            let [x, y] = self.at(d, 0);
            must(w, Command::Road { x, y });
            must(w, Command::Cable { x, y });
        }
        let [a, b] = self.at(9, 1);
        let [c, d] = self.at(10, 2);
        let (x, y) = (a.min(c), b.min(d));
        let turn = (self.side + if self.bank > 0 { 2 } else { 0 }) % 4;
        let kind = match w.site { Site::Glass | Site::Launch => Kind::Solar, _ => Kind::Wind };
        must(w, Command::Build { kind, x, y, turn });
        let n = w.field(x, y).building - 1;
        assert!(w.all().any(|(_, depot)| depot.kind == Kind::Depot && depot.reach.iter().any(|r| r.0 == n)), "{:?}: unreachable {kind:?} at {x},{y}", w.site);
    }
}

/// Occupied plots retain their original corners, including the railway,
/// stream bed and every engineering work. Limit the rise towards the hills
/// by what a slope of one step per field can reach from all these edges.
pub(super) fn raise(w: &mut World) {
    let (_, natural) = relief::isle(w.site, w.seed);
    let keep = approaches(w);
    let trail = Trail::find(w, &natural, &keep);
    if trail.is_none() {
        println!("{:?}: no road up the hill", w.site);
    }
    foothills(w, &keep);
    let mut fixed = vec![false; w.land.len()];
    for (i, f) in w.fields.iter().enumerate() {
        let p = place(i);
        // Around the town the ground stays as level as it is, to build on.
        let town = [0, 1].map(|k| (p[k] - M).abs() as f32).iter().map(|d| d.powi(3)).sum::<f32>().cbrt() < 21.0;
        if town || lot(w.site, p[0], p[1]) || f.made || f.building != 0 || f.top != Top::Free || f.above != 0 || matches!(f.ground, Ground::Water | Ground::Deck) || w.link_over(i).is_some() {
            for c in corners(p) { fixed[c] = true; }
        }
    }
    if let Some(trail) = &trail {
        trail.grade(w, &mut fixed);
    }
    for (i, h) in w.land.iter_mut().enumerate() {
        if fixed[i] { continue; }
        // A wider island exposes more of each natural formation above the
        // town. Keep the generator's basins, tables and jagged crests.
        *h = (*h).max(natural[i] + 2);
    }
    // Two sweeps find the nearest lower field along either axis.
    let stride = ROW as usize;
    for i in 0..w.land.len() {
        if fixed[i] { continue; }
        if i >= stride { w.land[i] = w.land[i].min(w.land[i - stride] + 1); }
        if i % stride > 0 { w.land[i] = w.land[i].min(w.land[i - 1] + 1); }
    }
    for i in (0..w.land.len()).rev() {
        if fixed[i] { continue; }
        if i + stride < w.land.len() { w.land[i] = w.land[i].min(w.land[i + stride] + 1); }
        if i % stride + 1 < stride { w.land[i] = w.land[i].min(w.land[i + 1] + 1); }
    }
    for i in 0..w.fields.len() {
        let [x, y] = place(i);
        if w.fields[i].ground == Ground::Rock && w.fields[i].building == 0 {
            w.fields[i].level = w.level(x, y);
        }
    }
    if let Some(trail) = trail {
        trail.build(w);
    }
}
