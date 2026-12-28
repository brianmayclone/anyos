//! Where supplies and recipes stand in the bag. It never grows out of the
//! picture: first it gets wider, then its rows roll. Somebody can also pull it
//! to another size by its edges.

use core::sync::atomic::{AtomicI32, Ordering::Relaxed};

pub const CELL: (i32, i32) = (62, 50);
pub const RECIPE: (i32, i32) = (186, 38);
/// Next to each other as long as the picture is high enough, and at most.
const COLUMNS: i32 = 12;
const MOST: i32 = 20;
/// Rows of recipes the bag has room for, if the picture has.
const RECIPES: i32 = 12;
/// First row below the tabs.
pub const TOP: i32 = 78;
const FOOT: i32 = 12;
const RIM: i32 = 18;
/// The bar with the slots below stays in view, with a gap.
const BAR: i32 = 72;
/// How far from an edge it is still caught, and the same for corners.
const EDGE: i32 = 5;
pub const CORNER: i32 = 14;

/// The first row in view.
static FIRST: AtomicI32 = AtomicI32::new(0);

/// Move the rows; as far as there are any.
pub fn roll(rows: i32) {
    FIRST.fetch_add(rows, Relaxed);
}

pub fn back() {
    FIRST.store(0, Relaxed);
}

pub struct Table {
    pub x: i32,
    pub y: i32,
    pub wide: i32,
    pub high: i32,
    /// Cells next to each other and rows in view.
    columns: i32,
    room: i32,
    pub cell: (i32, i32),
}

impl Table {
    /// For a picture of `w` by `h`, with so many `supplies` on the first page
    /// and `least` for the tabs. `wish` is the size somebody has chosen, zero
    /// where it shall fit by itself.
    pub fn new(w: i32, h: i32, recipes: bool, supplies: usize, least: i32, wish: [i32; 2]) -> Self {
        let rows = |columns: i32| (supplies as i32 + columns - 1) / columns;
        let fits = ((w - 40 - 2 * RIM + 4) / CELL.0).clamp(1, MOST);
        let space = (h - BAR - TOP - FOOT).max(CELL.1);
        let columns = (COLUMNS.min(fits)..=fits).find(|c| rows(*c) * CELL.1 <= space).unwrap_or(fits);
        let own = (columns * CELL.0 + 2 * RIM - 4).max(least);
        let wide = if wish[0] > 0 { wish[0].min(w - 24).max(least) } else { own };
        let columns = (wide - 2 * RIM + 4) / CELL.0;
        let own = (rows(columns) * CELL.1).max(RECIPES * RECIPE.1).min(space);
        let high = TOP + FOOT + if wish[1] > 0 { (wish[1] - TOP - FOOT).clamp((2 * CELL.1).min(space), space) } else { own };
        let mut cell = if recipes { RECIPE } else { CELL };
        let columns = ((wide - 2 * RIM + 4) / cell.0).max(1);
        // What is left over makes the cells wider.
        cell.0 = (wide - 2 * RIM + 4) / columns;
        Self { x: (w - wide) / 2, y: ((h - 60 - high) / 2).max(4), wide, high, columns, room: ((high - TOP - FOOT) / cell.1).max(1), cell }
    }

    fn rows(&self, count: usize) -> i32 {
        (count as i32 + self.columns - 1) / self.columns
    }

    /// The first row in view of a page with so many cells.
    pub fn first(&self, count: usize) -> i32 {
        let at = FIRST.load(Relaxed).clamp(0, (self.rows(count) - self.room).max(0));
        FIRST.store(at, Relaxed);
        at
    }

    /// Where a cell is, if it is in view.
    pub fn place(&self, i: usize, first: i32) -> Option<(i32, i32)> {
        let row = i as i32 / self.columns - first;
        (0..self.room).contains(&row).then(|| (self.x + RIM + i as i32 % self.columns * self.cell.0, self.y + TOP + row * self.cell.1))
    }

    /// Which cell lies at a point of the picture.
    pub fn at(&self, x: i32, y: i32, count: usize) -> Option<usize> {
        let first = self.first(count);
        (0..count).find(|i| self.place(*i, first).is_some_and(|(a, b)| (a..a + self.cell.0 - 4).contains(&x) && (b..b + self.cell.1 - 3).contains(&y)))
    }

    pub fn holds(&self, x: i32, y: i32) -> bool {
        (self.x..self.x + self.wide).contains(&x) && (self.y..self.y + self.high).contains(&y)
    }

    /// The edge or corner at a point: -1, 0 or 1 to the side and down.
    pub fn edge(&self, x: i32, y: i32) -> Option<[i32; 2]> {
        let (right, down) = (self.x + self.wide - 1 - x, self.y + self.high - 1 - y);
        let (left, up) = (x - self.x, y - self.y);
        if [left, right, up, down].into_iter().any(|far| far < -EDGE) {
            return None;
        }
        let side = |before: i32, after: i32, reach: i32| (after < reach) as i32 - (before < reach) as i32;
        let corner = [side(left, right, CORNER), side(up, down, CORNER)];
        if corner[0] != 0 && corner[1] != 0 {
            return Some(corner);
        }
        Some([side(left, right, EDGE), side(up, down, EDGE)]).filter(|e| *e != [0, 0])
    }

    /// The bar on the right that tells there is more: left, top, height.
    pub fn bar(&self, count: usize) -> Option<(i32, i32, i32)> {
        let (rows, first) = (self.rows(count), self.first(count));
        let all = self.room * self.cell.1 - 4;
        (rows > self.room).then(|| {
            let long = (all * self.room / rows).max(24);
            (self.x + self.wide - 10, self.y + TOP + (all - long) * first / (rows - self.room), long)
        })
    }
}
