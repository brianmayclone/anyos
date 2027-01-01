//! How an isle comes to be: its outline, a level valley around the heart, soft
//! hills with terraces, a road up to at least one of them and streams that
//! never flow uphill.

use alloc::collections::BinaryHeap;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Reverse;

use super::island::{index, inside, place, Field, Ground, AROUND, SIDE};
use super::land::{corner, drains, flat, BASE, ROW, TOP};
use super::sites::Site;
use crate::math::{hash, noise, smooth, sqrt};

/// So much larger than the flat isles of old games.
const MORE: f32 = 7.0;
/// Fields from the middle to the sky behind the quay.
pub const QUAY: i32 = 18;
/// The same on the flat isles.
pub const OLD_QUAY: i32 = 11;
/// Steps a road climbs at least somewhere.
pub const CLIMB: u8 = 2;

/// The hills of one isle.
struct Hills {
    /// Steps of the highest one.
    top: f32,
    /// Fields from one hill to the next, as a share.
    pace: f32,
    /// Steps between two terraces.
    tread: f32,
    /// How often there is a bare wall instead of a slope, 0 to 1.
    walls: f32,
    stream: Option<Brook>,
}
struct Brook {
    wide: i32,
    lake: i32,
    /// Fields from the spring to the rim, at least.
    long: i32,
}

fn hills(site: Site) -> Hills {
    let h = |top, pace, tread, walls, stream| Hills { top, pace, tread, walls, stream };
    match site {
        Site::Home => h(8.0, 0.085, 3.0, 0.35, Some(Brook { wide: 1, lake: 1, long: 14 })),
        Site::Spring => h(14.0, 0.080, 4.0, 0.45, Some(Brook { wide: 2, lake: 3, long: 24 })),
        Site::Glass => h(6.0, 0.130, 2.0, 0.0, None),
        Site::Storm => h(11.0, 0.075, 4.0, 0.55, None),
        Site::Growth => h(9.0, 0.080, 3.0, 0.25, Some(Brook { wide: 1, lake: 3, long: 16 })),
        Site::Archive => h(9.0, 0.090, 3.0, 0.80, None),
        Site::Launch => h(6.0, 0.070, 3.0, 0.30, None),
        Site::Wreck => h(9.0, 0.095, 3.0, 0.45, None),
        Site::Orbit => h(0.0, 0.1, 1.0, 0.0, None),
    }
}

/// Fields and heights of a place nobody has touched yet.
pub fn isle(site: Site, seed: u32) -> (Vec<Field>, Vec<u8>) {
    if site == Site::Orbit {
        return (site.ground(seed), flat());
    }
    let mut fields = outline(site, seed);
    let salt = hash(seed ^ 0x4111 ^ (site as u32) << 9);
    let plan = hills(site);
    let mut land = raise(site, &plan, salt);
    let kept = ramp(&fields, &mut land);
    if let Some(brook) = &plan.stream {
        dig(&mut fields, &mut land, &kept, brook, salt);
    }
    (fields, land)
}

/// Round with a frayed edge, and for all but the first one a quay.
fn outline(site: Site, seed: u32) -> Vec<Field> {
    let mid = SIDE as f32 / 2.0;
    let home = site == Site::Home;
    let salt = if home { seed } else { hash(seed ^ (site as u32) << 8) };
    let ([kx, ky], pace, fray, size) = if home { ([0.8, 1.15], 0.22, 5.0, 10.5) } else { ([0.95, 1.05], 0.24, 4.0, site.place().size) };
    let mut fields: Vec<Field> = (0..(SIDE * SIDE) as usize)
        .map(|i| {
            let [x, y] = place(i);
            let (dx, dy) = (x as f32 + 0.5 - mid, y as f32 + 0.5 - mid);
            let far = sqrt(dx * dx * kx + dy * dy * ky);
            let rock = far < size + MORE + fray * noise(x as f32 * pace, y as f32 * pace, salt);
            Field { ground: if rock { Ground::Rock } else { Ground::Sky }, ..Field::default() }
        })
        .collect();
    if !home {
        let m = SIDE / 2;
        for y in m..m + 5 {
            for x in m + 5..SIDE {
                let f = &mut fields[index(x, y)];
                f.ground = if x >= m + QUAY { Ground::Sky } else if f.ground == Ground::Sky { Ground::Deck } else { f.ground };
                f.level = BASE;
            }
        }
    }
    fields
}

/// Corners that stay as high as the valley: around the heart and to the quay.
pub fn valley(x: i32, y: i32) -> bool {
    let m = SIDE / 2;
    let (dx, dy) = ((x - m) as f32, (y - m) as f32 - 1.5);
    dx * dx / 64.0 + dy * dy / 46.0 <= 1.0 || (x >= m && (m - 1..=m + 6).contains(&y))
}

fn raise(site: Site, plan: &Hills, salt: u32) -> Vec<u8> {
    let mid = SIDE as f32 / 2.0;
    let mut h: Vec<i32> = (0..ROW * ROW)
        .map(|i| {
            let (x, y) = ((i % ROW) as f32, (i / ROW) as f32);
            let (dx, dy) = (x - mid, y - mid);
            let far = sqrt(dx * dx + dy * dy);
            let n = noise(x * plan.pace, y * plan.pace, salt) * 0.8 + noise(x * plan.pace * 2.7, y * plan.pace * 2.7, salt ^ 5) * 0.2;
            let hill = smooth(0.34, 0.74, n);
            let k = match site {
                // One mountain in the north, all else is lower.
                Site::Spring => (1.0 - sqrt((dx + 3.0) * (dx + 3.0) + (dy + 14.0) * (dy + 14.0)) / 16.0).max(hill * 0.45),
                // A ridge from one end to the other.
                Site::Storm => (1.0 - (dx * 0.5 + dy + 13.0 + (n - 0.5) * 8.0).abs() / 8.0).max(hill * 0.4),
                // A bowl with a rim.
                Site::Growth => smooth(7.0, 22.0, far) * (0.35 + 0.65 * hill),
                // A plain behind a low wall.
                Site::Launch => smooth(15.0, 21.0, far) * (0.3 + 0.7 * hill),
                _ => hill,
            };
            let v = k.clamp(0.0, 1.0) * plan.top;
            // Terraces: level, then a slope to the next one.
            let q = v / plan.tread;
            let step = q as i32 as f32;
            let up = (step + smooth(0.45, 1.0, q - step)) * plan.tread;
            i32::from(BASE) + (up + 0.5) as i32
        })
        .collect();
    let base = i32::from(BASE);
    for i in 0..h.len() {
        if valley(i as i32 % ROW, i as i32 / ROW) {
            h[i] = base;
        }
    }
    // Soft slopes: neighbours differ by one step, on a mountain by two, and
    // here and there is a bare wall.
    let steep: Vec<i32> = (0..ROW * ROW).map(|i| match noise((i % ROW) as f32 * 0.13, (i / ROW) as f32 * 0.13, salt ^ 77) {
            n if n < plan.walls * 0.5 => 4,
            n if n < 0.18 + plan.top * 0.016 => 2,
            _ => 1,
        }).collect();
    let mut open: BinaryHeap<Reverse<(i32, usize)>> = h.iter().copied().enumerate().map(|(i, v)| Reverse((v, i))).collect();
    while let Some(Reverse((v, i))) = open.pop() {
        if h[i] < v {
            continue;
        }
        let (x, y) = (i as i32 % ROW, i as i32 / ROW);
        for [dx, dy] in AROUND {
            let (a, b) = (x + dx, y + dy);
            if (0..ROW).contains(&a) && (0..ROW).contains(&b) {
                let k = corner(a, b);
                let most = v + steep[k].max(steep[i]);
                if h[k] > most {
                    h[k] = most;
                    open.push(Reverse((most, k)));
                }
            }
        }
    }
    h.into_iter().map(|v| v.clamp(0, i32::from(TOP)) as u8).collect()
}

/// The four corners of a field.
fn around([x, y]: [i32; 2]) -> [usize; 4] {
    [corner(x, y), corner(x + 1, y), corner(x + 1, y + 1), corner(x, y + 1)]
}

/// Cut a road out of the valley into the slope: one step up, one field level.
/// Of all straight ways to one side the one with the least work and room at its
/// end wins, so up to four hills can be reached.
/// Marks the corners no stream may touch.
fn ramp(fields: &[Field], land: &mut [u8]) -> Vec<bool> {
    let m = SIDE / 2;
    let rock = |[x, y]: [i32; 2]| inside(x, y) && fields[index(x, y)].ground == Ground::Rock;
    let mut all: Vec<(usize, u8)> = Vec::new();
    for side in 0..4usize {
        let mut best: Option<(i32, Vec<(usize, u8)>)> = None;
        let d = AROUND[side];
        let across = [d[1].abs(), d[0].abs()];
        for lane in -9..10 {
            let begin = [m + across[0] * lane, m + 1 + across[1] * lane];
            let at = |i: i32| [begin[0] + d[0] * i, begin[1] + d[1] * i];
            // The two corners a field has on its far side.
            let gate = |i: i32| {
                let [x, y] = at(i);
                let c = around([x, y]);
                [[c[1], c[2]], [c[2], c[3]], [c[0], c[3]], [c[0], c[1]]][side]
            };
            let Some(first) = (3..20).find(|i| gate(*i).iter().any(|c| land[*c] != BASE)) else { continue };
            if !(0..first).all(|i| around(at(i)).iter().all(|c| land[*c] == BASE) && rock(at(i))) {
                continue;
            }
            let (mut level, mut work, mut cut) = (BASE, 0, Vec::new());
            for i in first..first + 14 {
                if !rock(at(i)) || !rock(at(i + 1)) {
                    break;
                }
                let natural = gate(i).map(|c| land[c]);
                let goal = natural[0].min(natural[1]);
                if goal > level && (i - first) % 2 == 0 {
                    level += 1;
                }
                for c in gate(i) {
                    work += i32::from(land[c].abs_diff(level));
                    cut.push((c, level));
                }
                // Room for more than the road itself.
                let there = at(i + 1);
                let beside = |k: i32| [there[0] + across[0] * k, there[1] + across[1] * k];
                let level_there = |p: [i32; 2]| rock(p) && around(p).iter().all(|c| land[*c] == level);
                let room = (0..4).take_while(|k| level_there(beside(*k))).count() as i32 + (1..4).take_while(|k| level_there(beside(-k))).count() as i32;
                if level >= BASE + CLIMB && natural == [level; 2] && room >= 3 {
                    let price = work * 3 + (i - first) - room * 2 - i32::from(level - BASE) * 4;
                    if best.as_ref().is_none_or(|b| price < b.0) {
                        cut.extend((-3..4).map(beside).filter(|p| level_there(*p)).flat_map(around).map(|c| (c, level)));
                        best = Some((price, cut));
                    }
                    break;
                }
            }
        }
        // Two ways must not cut into each other.
        if let Some((_, cut)) = best.filter(|b| b.1.iter().all(|c| all.iter().all(|a| a.0 != c.0))) {
            all.extend(cut);
        }
    }
    let cut = if all.is_empty() { terrace(&rock) } else { all };
    let mut kept = vec![false; land.len()];
    for (c, level) in cut {
        land[c] = level;
        kept[c] = true;
    }
    kept
}

/// No hill is near enough: heap one up beside the valley, with a road.
fn terrace(rock: &dyn Fn([i32; 2]) -> bool) -> Vec<(usize, u8)> {
    let m = SIDE / 2;
    for (side, wide) in [(3usize, 4), (2, 4), (1, 4), (0, 4), (3, 3), (2, 3), (1, 3), (0, 3)] {
        let d = AROUND[side];
        let across = [d[1].abs(), d[0].abs()];
        for lane in (0..19).map(|n| if n % 2 == 0 { n / 2 } else { -n / 2 - 1 }) {
            let at = |i: i32, k: i32| [m + across[0] * (lane + k) + d[0] * i, m + 1 + across[1] * (lane + k) + d[1] * i];
            let Some(first) = (5..16).find(|i| (0..wide).all(|k| !valley(at(*i, k)[0], at(*i, k)[1]))) else { continue };
            if !(first - 2..first + 6).all(|i| (0..wide).all(|k| rock(at(i, k)))) {
                continue;
            }
            let mut list = Vec::new();
            for i in 0..7 {
                for k in 0..=wide {
                    let [x, y] = at(first + i, k);
                    list.push((corner(x, y), BASE + [0, 1, 1, 2, 2, 2, 2][i as usize]));
                }
            }
            return list;
        }
    }
    Vec::new()
}

/// Let a spring rise high up and find its way to the rim.
fn dig(fields: &mut [Field], land: &mut [u8], kept: &[bool], brook: &Brook, salt: u32) {
    let held = |x: i32, y: i32| (0..ROW).contains(&x) && (0..ROW).contains(&y) && kept[corner(x, y)];
    let near = |x: i32, y: i32| (-2..=2).any(|a| (-2..=2).any(|b| valley(x + a, y + b) || held(x + a, y + b)));
    let rock = |f: &[Field], x: i32, y: i32| inside(x, y) && f[index(x, y)].ground == Ground::Rock;
    let low = |land: &[u8], p: [i32; 2]| around(p).iter().map(|c| land[*c]).min().unwrap_or(BASE);
    let mut spring = None;
    for i in 0..fields.len() {
        let [x, y] = place(i);
        let inner = (-4..=4).step_by(4).all(|a| (-4..=4).step_by(4).all(|b| rock(fields, x + a, y + b)));
        if inner && !near(x, y) {
            let key = (low(land, [x, y]), hash(salt ^ i as u32));
            if spring.is_none_or(|(k, _)| key > k) {
                spring = Some((key, [x, y]));
            }
        }
    }
    let Some((_, start)) = spring else { return };
    // The cheapest way: down is easy, up has to be dug, bends are pleasant.
    let mut price = vec![u32::MAX; fields.len()];
    let mut back = vec![usize::MAX; fields.len()];
    let mut open = BinaryHeap::from([Reverse((0u32, index(start[0], start[1])))]);
    price[index(start[0], start[1])] = 0;
    let (mut mouth, mut spare) = (None, None);
    while let Some(Reverse((cost, i))) = open.pop() {
        if cost > price[i] {
            continue;
        }
        let [x, y] = place(i);
        let edge = AROUND.iter().any(|d| inside(x + d[0], y + d[1]) && fields[index(x + d[0], y + d[1])].ground == Ground::Sky);
        if edge {
            // Not over the next rim if there is one farther away.
            let far = (x - start[0]).abs() + (y - start[1]).abs();
            if far >= brook.long {
                mouth = Some(i);
                break;
            }
            if spare.is_none_or(|(f, _)| far > f) {
                spare = Some((far, i));
            }
            continue;
        }
        for [dx, dy] in AROUND {
            let (a, b) = (x + dx, y + dy);
            if !rock(fields, a, b) || near(a, b) {
                continue;
            }
            let (here, there) = (i32::from(low(land, [x, y])), i32::from(low(land, [a, b])));
            let wild = (noise(a as f32 * 0.4, b as f32 * 0.4, salt ^ 31) * 14.0) as u32;
            let more = cost + 4 + wild + if there > here { (there - here) as u32 * 14 } else { 0 };
            let k = index(a, b);
            if more < price[k] {
                (price[k], back[k]) = (more, i);
                open.push(Reverse((more, k)));
            }
        }
    }
    let Some(mut at) = mouth.or(spare.map(|s| s.1)) else { return };
    let mut way = vec![at];
    while back[at] != usize::MAX {
        at = back[at];
        way.push(at);
    }
    way.reverse();
    // The bed never goes up again.
    let mut level = u8::MAX;
    let mut bed: Vec<(usize, u8)> = Vec::new();
    for (n, i) in way.iter().enumerate() {
        let [x, y] = place(*i);
        level = level.min(low(land, [x, y]));
        let ahead = way.get(n + 1).or(way.get(n.wrapping_sub(1))).map_or([x, y + 1], |k| place(*k));
        let side = if ahead[0] == x { [1, 0] } else { [0, 1] };
        for w in 0..brook.wide {
            bed.push((index(x + side[0] * w, y + side[1] * w), level));
        }
    }
    // A lake where the ground is level for the longest stretch.
    let calm = |n: usize| {
        let l = bed[n].1;
        let run = bed[n..].iter().take_while(|b| b.1 == l).count().min(bed[..n].iter().rev().take_while(|b| b.1 == l).count());
        let [x, y] = place(bed[n].0);
        let room = (-2..=2).all(|a| (-2..=2).all(|b| rock(fields, x + a * 2, y + b * 2) && !near(x + a, y + b)));
        (room, run)
    };
    if let Some(n) = (0..bed.len()).filter(|n| calm(*n).0).max_by_key(|n| (calm(*n).1, Reverse(*n))) {
        let (l, [x, y], r) = (bed[n].1, place(bed[n].0), brook.lake);
        for a in -r..=r {
            for b in -r..=r {
                let k = [x + a, y + b];
                // Only where it lies below its banks, or it would run out.
                if a * a + b * b <= r * r && rock(fields, k[0], k[1]) && !near(k[0], k[1]) && low(land, k) + 1 >= l {
                    bed.push((index(k[0], k[1]), l));
                }
            }
        }
    }
    for (i, l) in &bed {
        let [x, y] = place(*i);
        if !rock(fields, x, y) && fields[*i].ground != Ground::Water {
            continue;
        }
        let f = &mut fields[*i];
        f.level = if f.ground == Ground::Water { f.level.min(*l) } else { *l };
        f.ground = Ground::Water;
    }
    // A puddle beside the lake that has no way out stays dry.
    for (i, side) in drains(fields) {
        if side.is_none() {
            (fields[i].ground, fields[i].level) = (Ground::Rock, 0);
        }
    }
    // Banks are never lower than the water beside them.
    for i in 0..fields.len() {
        if fields[i].ground == Ground::Water {
            for c in around(place(i)) {
                land[c] = land[c].max(fields[i].level);
            }
        }
    }
}
