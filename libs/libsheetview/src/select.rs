//! What is selected and how the keys move it.
use crate::axis::Axis;
use alloc::{vec, vec::Vec};
use libsheet::{place::{COLUMNS, ROWS}, sheet::Sheet, Area, At};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

/// Several areas, the last one is the one that keys and the pointer change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    /// The cell that takes what is typed
    pub active: At,
    pub areas: Vec<Area>,
    /// The corner across from `active` that moves
    moving: At,
}

impl Default for Selection {
    fn default() -> Self {
        Selection::cell(At::new(0, 0))
    }
}

/// An area grown until it cuts no merged cells.
pub fn whole(sheet: &Sheet, mut area: Area) -> Area {
    loop {
        let grown = sheet.merged.iter().filter(|m| m.common(&area).is_some()).fold(area, |a, m| a.with(m));
        if grown == area {
            return area;
        }
        area = grown;
    }
}

impl Selection {
    pub fn cell(at: At) -> Self {
        Selection { active: at, areas: vec![Area::cell(at)], moving: at }
    }
    pub fn area(area: Area) -> Self {
        Selection { active: area.first, areas: vec![area], moving: area.last }
    }
    pub fn last(&self) -> Area {
        self.areas.last().copied().unwrap_or(Area::cell(self.active))
    }
    /// One cell, or one merged cell.
    pub fn is_single(&self, sheet: &Sheet) -> bool {
        self.areas.len() == 1 && (self.last() == Area::cell(self.active) || sheet.merged_at(self.active) == Some(self.last()))
    }
    /// A click on a cell.
    pub fn go(&mut self, sheet: &Sheet, at: At) {
        let area = whole(sheet, Area::cell(at));
        *self = Selection { active: area.first, areas: vec![area], moving: area.first };
    }
    /// A click with Ctrl: one more area.
    pub fn add(&mut self, sheet: &Sheet, at: At) {
        let area = whole(sheet, Area::cell(at));
        (self.active, self.moving) = (area.first, area.first);
        self.areas.push(area);
    }
    /// The pointer or Shift: from the active cell to this one.
    pub fn stretch(&mut self, sheet: &Sheet, to: At) {
        self.moving = to;
        let area = whole(sheet, Area::new(self.active, to));
        match self.areas.last_mut() {
            Some(last) => *last = area,
            None => self.areas.push(area),
        }
    }
    /// Whole columns or rows, from one to another.
    pub fn lines(&mut self, columns: bool, from: u32, to: u32, more: bool) {
        let last = At::new(ROWS - 1, COLUMNS - 1);
        let (one, other) = if columns { (At::new(0, from), At::new(last.row, to)) } else { (At::new(from, 0), At::new(to, last.column)) };
        if !more {
            self.areas.clear();
        }
        self.areas.push(Area::new(one, other));
        (self.active, self.moving) = (one, other);
    }
    /// Arrow keys. `far` goes to the end of the filled cells, `stretch` keeps the start.
    pub fn step(&mut self, sheet: &Sheet, across: &Axis, down: &Axis, way: Way, far: bool, stretch: bool) {
        let from = if stretch { self.moving } else { self.active };
        // Out of a merged cell, not through it
        let around = whole(sheet, Area::cell(from));
        let start = match way {
            Way::Up => At::new(around.first.row, from.column),
            Way::Left => At::new(from.row, around.first.column),
            Way::Down => At::new(around.last.row, from.column),
            Way::Right => At::new(from.row, around.last.column),
        };
        let next = if far { jump(sheet, across, down, start, way) } else { neighbour(across, down, start, way) }.unwrap_or(start);
        if stretch { self.stretch(sheet, next) } else { self.go(sheet, next) }
    }
    /// Where the moving corner is, to keep it in view.
    pub fn moving(&self) -> At {
        self.moving
    }
    /// Return and Tab go through a selected area and stay in it. `None` when only one
    /// cell is selected.
    pub fn next_inside(&mut self, sheet: &Sheet, by_row: bool, back: bool) -> Option<At> {
        if self.is_single(sheet) || self.areas.len() != 1 {
            return None;
        }
        let area = self.last();
        let (width, height) = (area.columns() as u64, area.rows() as u64);
        let (x, y) = ((self.active.column - area.first.column) as u64, (self.active.row - area.first.row) as u64);
        let count = width * height;
        let place = if by_row { y * width + x } else { x * height + y };
        for step in 1..=count.min(100_000) {
            let place = if back { place + count - step % count } else { place + step } % count;
            let (x, y) = if by_row { (place % width, place / width) } else { (place / height, place % height) };
            let at = At::new(area.first.row + y as u32, area.first.column + x as u32);
            if sheet.merged_at(at).is_none_or(|m| m.first == at) {
                self.active = at;
                return Some(at);
            }
        }
        None
    }
}

fn neighbour(across: &Axis, down: &Axis, at: At, way: Way) -> Option<At> {
    Some(match way {
        Way::Up => At::new(down.shown(at.row.checked_sub(1)?, false)?, at.column),
        Way::Down => At::new(down.shown(Some(at.row + 1).filter(|&r| r < ROWS)?, true)?, at.column),
        Way::Left => At::new(at.row, across.shown(at.column.checked_sub(1)?, false)?),
        Way::Right => At::new(at.row, across.shown(Some(at.column + 1).filter(|&c| c < COLUMNS)?, true)?),
    })
}

/// To the last filled cell before a gap, over a gap to the next filled one, or to the end.
fn jump(sheet: &Sheet, across: &Axis, down: &Axis, from: At, way: Way) -> Option<At> {
    let filled = |at: At| sheet.cell(at).is_some_and(|c| !c.is_blank());
    let next = neighbour(across, down, from, way)?;
    if filled(from) && filled(next) {
        let mut at = next;
        while let Some(more) = neighbour(across, down, at, way).filter(|&n| filled(n)) {
            at = more;
        }
        return Some(at);
    }
    if filled(next) {
        return Some(next);
    }
    // Only cells that exist are looked at, a column has a million places
    let shown = |at: &At| across.size(at.column) > 0 && down.size(at.row) > 0;
    let found = match way {
        Way::Up | Way::Down => {
            let mut rows = sheet.rows().filter(|(_, r)| r.get(from.column).is_some_and(|c| !c.is_blank())).map(|(n, _)| At::new(n, from.column)).filter(shown);
            if way == Way::Down { rows.find(|a| a.row > from.row) } else { rows.rev().find(|a| a.row < from.row) }
        }
        Way::Left | Way::Right => sheet.row(from.row).and_then(|r| {
            let mut cells = r.cells().iter().filter(|c| !c.1.is_blank()).map(|c| At::new(from.row, c.0)).filter(shown);
            if way == Way::Right { cells.find(|a| a.column > from.column) } else { cells.rev().find(|a| a.column < from.column) }
        }),
    };
    found.or_else(|| {
        Some(match way {
            Way::Up => At::new(down.shown(0, true)?, from.column),
            Way::Down => At::new(down.shown(ROWS - 1, false)?, from.column),
            Way::Left => At::new(from.row, across.shown(0, true)?),
            Way::Right => At::new(from.row, across.shown(COLUMNS - 1, false)?),
        })
    })
}
