//! Old chests are opened, and somebody gets to know where the next place is.

use alloc::vec::Vec;

use super::Sim;
use crate::block;
use crate::land::hoard::{self, Chart, Found, MOST};
use crate::land::{dice, Kind};
use crate::life::village::Speech;
use crate::physics::Cell;

/// So near to a place somebody has found it.
const THERE: i32 = 14;
/// Chests with a chart, of a hundred.
const CHARTS: u32 = 65;

impl Sim {
    /// Open a chest nobody has opened yet.
    pub fn open_chest(&mut self, person: u32, at: Cell) -> Option<Found> {
        let [x, y, z] = at;
        let set = block::set(self.world.get_block(x, y, z)).filter(|s| s.item == block::CHEST && !s.open)?;
        self.world.set_block(x, y, z, block::set_cell(block::Set { open: true, ..set }));
        let goods = match self.world.lines.find(x, z).filter(|f| f.cells.contains_key(&at)) {
            Some(_) => hoard::buried(self.world.seed, at),
            None => hoard::goods(self.world.seed, at, self.world.site(x, z).map_or(Kind::Tower, |s| s.kind)),
        };
        let n = dice(self.world.seed ^ y as u32, x, z, 61);
        let chart = (n % 100 < CHARTS).then(|| self.show_way(person, at, n >> 8)).flatten();
        Some(Found { goods, chart })
    }

    /// Somebody hears of an old place around here.
    pub fn show_way(&mut self, person: u32, from: Cell, n: u32) -> Option<Chart> {
        if self.world.land == 0 {
            return None;
        }
        let known = self.charts.entry(person).or_default();
        let here = self.world.site(from[0], from[2]).map(|s| s.pos);
        // Nobody is sent to where they stand.
        let mut all: Vec<Chart> = known.clone();
        all.extend(here.map(|at| Chart { at, kind: Kind::Tower, seen: true }));
        let chart = hoard::next(self.world.lines.of, from, &all, n)?;
        self.learn_way(person, chart);
        Some(chart)
    }

    /// Friends in a village show the way with every third favour.
    pub fn told_way(&mut self, person: u32, speech: &Speech, at: Cell) -> Option<Chart> {
        let now = speech.thanks && speech.friend % 3 == 2;
        now.then(|| self.show_way(person, at, speech.friend as u32 + speech.name as u32)).flatten()
    }

    pub fn learn_way(&mut self, person: u32, chart: Chart) {
        let known = self.charts.entry(person).or_default();
        if known.iter().any(|c| c.at == chart.at) {
            return;
        }
        if known.len() >= MOST {
            // The oldest one that has been visited makes room.
            let old = known.iter().position(|c| c.seen).unwrap_or(0);
            known.remove(old);
        }
        known.push(chart);
    }

    /// Whether somebody has just arrived at a place of their charts.
    pub fn arrive(&mut self, person: u32, [x, _, z]: Cell) -> Option<Chart> {
        let chart = self.charts.get_mut(&person)?.iter_mut().find(|c| !c.seen && (c.at[0] - x).abs() < THERE && (c.at[2] - z).abs() < THERE)?;
        chart.seen = true;
        Some(*chart)
    }
}
