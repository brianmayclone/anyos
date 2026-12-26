//! Villages that no train has ever come to, worth a line of their own.

use alloc::vec::Vec;

use super::{near, Kind, Lines, SQUARE};
use crate::math::length;

/// Blocks from every stop of the line: a way worth a train.
pub const NEAR: i32 = 1400;
pub const FAR: i32 = 4200;
const STOPS: core::ops::RangeInclusive<i32> = 0..=4;
const MOST: usize = 4;

/// Looks through the land strip by strip, as it takes a while.
#[derive(Default)]
pub struct Search {
    stops: Vec<[i32; 3]>,
    strip: i32,
    over: bool,
    all: Vec<(i32, [i32; 2])>,
}

impl Search {
    /// Look at so many more strips.
    pub fn go(&mut self, lines: &Lines, strips: i32) {
        if self.over {
            return;
        }
        if self.stops.is_empty() {
            self.stops = STOPS.filter_map(|k| lines.village(k)).collect();
        }
        let (Some(first), Some(last)) = (self.stops.first().copied(), self.stops.last().copied()) else { return self.over = true };
        let wide = FAR / SQUARE + 1;
        let end = (last[0] - first[0]) / SQUARE + 2 * wide;
        for strip in self.strip..(self.strip + strips).min(end + 1) {
            for b in -wide..=wide {
                let Some(site) = near(lines.of, first[0] + (strip - wide) * SQUARE, first[2] + b * SQUARE) else { continue };
                let [x, _, z] = site.pos;
                let far = self.stops.iter().map(|v| length([(v[0] - x) as f32, 0.0, (v[2] - z) as f32]) as i32).min().unwrap_or(0);
                if site.kind == Kind::Village && !site.station && (NEAR..=FAR).contains(&far) {
                    self.all.push((far, [x, z]));
                }
            }
        }
        self.strip += strips;
        self.over = self.strip > end;
        if self.over {
            self.all.sort_unstable();
            self.all.dedup();
            self.all.truncate(MOST);
        }
    }

    /// The nearest ones, once all were looked at.
    pub fn found(&self) -> impl Iterator<Item = [i32; 2]> + '_ {
        self.all.iter().filter(|_| self.over).map(|a| a.1)
    }
}
