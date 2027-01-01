//! The ground of every isle: almost as large as the map allows, with a level
//! valley in the middle and terraces above or below it. What lies between the
//! districts stays free, see `lot`, and a bay waits for new land, see `works`.

use super::works::Bay;
use super::*;

/// How far the rock reaches from the middle of the map.
const REACH: f32 = 27.0;

/// Sky that stays open when an isle is made larger: behind the quay, where new
/// land will be filled in, and west of the isles with a lift, tunnel or viaduct.
fn open(site: Site, x: i32, y: i32) -> bool {
    let quay = site != Site::Home && x >= M + 11 && (M - 2..M + 7).contains(&y);
    let headland = matches!(site, Site::Storm | Site::Archive | Site::Wreck) && x < 14 && (30..43).contains(&y);
    quay || headland || Bay::of(site).is_some_and(|b| b.covers(x, y))
}

/// More rock around an isle, a square with round and frayed corners.
pub(super) fn widen(w: &mut World) {
    let orbit = w.site == Site::Orbit;
    let source: Vec<i32> = (0..SIDE).find(|y| (0..SIDE).any(|x| w.field(x, *y).ground == Ground::Water))
        .map_or(Vec::new(), |y| (0..SIDE).filter(|x| w.field(*x, y).ground == Ground::Water).collect());
    let first = (0..SIDE).find(|y| (0..SIDE).any(|x| w.field(x, *y).ground == Ground::Water));
    for i in 0..w.fields.len() {
        let [x, y] = place(i);
        let (dx, dy) = ((x - M) as f32 + 0.5, (y - M) as f32 + 0.5);
        let a = dy.atan2(dx) + w.site as u8 as f32;
        let edge = if orbit { REACH } else { REACH + 0.9 * (a * 3.0).sin() + 0.7 * (a * 7.0 + 1.0).cos() };
        let far = if orbit { dx.abs().max(dy.abs()).max((dx.abs() + dy.abs()) * 0.72) } else { (dx.abs().powi(3) + dy.abs().powi(3)).cbrt() };
        // New land needs firm ground all along its shore.
        let shore = Bay::of(w.site).is_some_and(|b| b.covers(x + 1, y) || b.covers(x + 4, y));
        if (far >= edge && !shore) || !(4..SIDE - 4).contains(&x) || !(4..SIDE - 4).contains(&y) || (!orbit && open(w.site, x, y)) {
            continue;
        }
        let f = &mut w.fields[i];
        if f.ground == Ground::Sky {
            f.ground = if orbit { Ground::Deck } else if first.is_some_and(|y0| y < y0) && source.contains(&x) { Ground::Water } else { Ground::Rock };
            f.level = BASE;
        }
    }
}

/// Plots that nobody builds on, level and beside a road: for the player.
pub(super) fn lot(site: Site, x: i32, y: i32) -> bool {
    let lots: &[[i32; 4]] = match site {
        Site::Home => &[[12, 29, 17, 33], [25, 41, 30, 44], [10, 54, 16, 57], [6, 23, 10, 27]],
        Site::Orbit => &[[15, 23, 21, 27], [39, 29, 45, 33], [27, 41, 33, 45], [39, 17, 45, 21]],
        Site::Wreck => &[[22, 29, 25, 33], [24, 40, 29, 43], [45, 15, 50, 19], [28, 9, 33, 13], [6, 47, 12, 51]],
        _ => &[[16, 29, 20, 33], [38, 40, 42, 43], [27, 40, 31, 43], [45, 15, 50, 19], [28, 9, 33, 13], [22, 53, 27, 56]],
    };
    lots.iter().any(|[a, b, c, d]| (*a..=*c).contains(&x) && (*b..=*d).contains(&y))
}

/// The steps from the valley to the northern terrace, from there to the crest
/// and from the valley down or up to the southern terrace.
pub(super) struct Terraces {
    pub north: i32,
    pub crest: i32,
    pub south: i32,
}
/// Corners of the valley that stay level around the heart and the quay.
const VALLEY: [i32; 2] = [27, 47];

impl Terraces {
    /// Roads from west to east, each with room for buildings on both sides.
    pub(super) fn rows(&self) -> Vec<i32> {
        let lower = VALLEY[0] - 1 - self.north.abs() - 2;
        let upper = lower - 6;
        vec![upper - self.crest.abs() - 3, upper, lower, 28, 34, 39, 44, 52]
    }
    /// Roads that lead north or south cross the steps straight on.
    pub(super) fn shape(&self, w: &mut World) {
        let upper = self.rows()[1];
        let climb = |far: i32, rise: i32| far.clamp(0, rise.abs()) * rise.signum();
        slope(w, |_, y| climb(VALLEY[0] - y, self.north) + climb(upper - y, self.crest) + climb(y - VALLEY[1], self.south));
    }
}

/// So many steps are added to every corner.
pub(super) fn slope(w: &mut World, more: impl Fn(i32, i32) -> i32) {
    for y in 0..land::ROW {
        for x in 0..land::ROW {
            let h = &mut w.land[land::corner(x, y)];
            *h = (i32::from(*h) + more(x, y)).clamp(0, i32::from(land::TOP)) as u8;
        }
    }
    for i in 0..w.fields.len() {
        let [x, y] = place(i);
        if w.fields[i].ground != Ground::Water {
            w.fields[i].level = w.level(x, y);
        }
    }
}

/// The first row of fields below the step of an isle with a stream.
pub(super) const STEP: i32 = 24;

/// The lake feeds a stream that turns west before the heart. The rock we
/// added around the settlement would otherwise trap the entire lower reach.
pub(super) fn step(w: &mut World) {
    let bend = STEP + 1;
    let bank = (0..SIDE).find(|&x| w.field(x, bend).ground == Ground::Water).expect("no spring");
    for x in (0..bank).rev() {
        let f = &mut w.fields[index(x, bend)];
        if f.ground == Ground::Sky {
            break;
        }
        f.ground = Ground::Water;
    }
    // A rock lip around the source stops the upper lake from emptying
    // backwards into the sky before it ever reaches the first wheel.
    for y in 1..STEP {
        for x in 1..SIDE - 1 {
            if w.field(x, y).ground != Ground::Water { continue; }
            for side in 0..4 {
                let [a, b] = World::neighbour(x, y, side);
                let f = &mut w.fields[index(a, b)];
                if f.ground == Ground::Sky {
                    f.ground = Ground::Rock;
                }
            }
        }
    }
    // Three terraces carry the mill race to the western rim. The road on
    // the south bank crosses each ramp at right angles to the contours.
    let height = |x: i32, y: i32| {
        let drops = [20, 18, 16].into_iter().filter(|&edge| x <= edge).count() as u8;
        BASE + u8::from(y <= STEP) - drops
    };
    for y in 0..land::ROW {
        for x in 0..land::ROW {
            w.land[land::corner(x, y)] = height(x, y);
        }
    }
    for (i, f) in w.fields.iter_mut().enumerate() {
        let [x, y] = place(i);
        f.level = height(x, y + 1);
    }
    assert!(w.drains().iter().all(|d| d.1.is_some()), "the spring needs an outlet");
}
