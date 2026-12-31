//! What depends on what. Sets of pairs, sorted by the cell that is needed, so that all
//! formulas behind a changed area are neighbours.
use crate::{formula::{Expr, Formula}, place::{Area, At}, sheet::SheetId, workbook::{same_name, Workbook}};
use alloc::{collections::{BTreeMap, BTreeSet}, vec::Vec};

pub type Place = (SheetId, At);

/// Areas are looked up by blocks of this many rows and columns.
const ROWS: u32 = 128;
const COLUMNS: u32 = 8;
/// An area with more blocks is kept in a list of its own.
const MOST: u64 = 64;
const NAMES_DEEP: usize = 16;

#[derive(Clone, Debug, Default)]
pub struct Links {
    /// Single cells and the formulas that need them
    cells: BTreeSet<(Place, Place)>,
    areas: BTreeSet<(SheetId, Area, Place)>,
    /// Which areas touch a block
    blocks: BTreeSet<(SheetId, u32, u32, Area)>,
    wide: BTreeSet<(SheetId, Area)>,
    /// Formulas that are calculated each time
    pub(super) volatile: BTreeSet<Place>,
    /// Array formulas and the areas they fill
    pub(crate) arrays: BTreeMap<Place, Area>,
}

fn blocks(area: &Area) -> Option<impl Iterator<Item = (u32, u32)>> {
    let (top, bottom) = (area.first.row / ROWS, area.last.row / ROWS);
    let (left, right) = (area.first.column / COLUMNS, area.last.column / COLUMNS);
    ((bottom - top + 1) as u64 * (right - left + 1) as u64 <= MOST).then(|| (top..=bottom).flat_map(move |r| (left..=right).map(move |c| (r, c))))
}

/// The areas that a formula reads, and whether it is calculated each time.
pub(super) fn needs(book: &Workbook, own: SheetId, formula: &Formula) -> (Vec<(SheetId, Area)>, bool) {
    let (mut found, mut volatile) = (Vec::new(), false);
    if let Some(tree) = formula.tree() {
        collect(book, own, tree, 0, &mut found, &mut volatile);
    }
    (found, volatile)
}

fn collect(book: &Workbook, own: SheetId, tree: &Expr, deep: usize, found: &mut Vec<(SheetId, Area)>, volatile: &mut bool) {
    tree.each(&mut |part| match part {
        Expr::Cell(sheet, _) | Expr::Area(sheet, ..) | Expr::Columns(sheet, ..) | Expr::Rows(sheet, ..) => {
            if let Some((_, area)) = part.area() {
                found.push((sheet.unwrap_or(own), area));
            }
        }
        Expr::Call(function, list) => {
            let definition = function.definition();
            *volatile |= definition.volatile();
            // They take as many cells as the first area has, more than the formula names
            if let ("SUMIF" | "AVERAGEIF", [first, _, third]) = (definition.english, list.as_slice()) {
                let size = |e: &Expr| e.area().map(|(_, a)| (a.rows(), a.columns()));
                *volatile |= size(first).is_none() || size(first) != size(third);
            }
        }
        // Which cells these are turns out only when it is calculated
        Expr::Two(crate::formula::Operator::Range, ..) => *volatile = true,
        Expr::Name(sheet, name) if deep < NAMES_DEEP => {
            if let Some(formula) = find_name(book, sheet.unwrap_or(own), name).and_then(|n| n.formula.tree()) {
                collect(book, own, formula, deep + 1, found, volatile);
            }
        }
        _ => {}
    });
}

/// A name of the sheet goes before one of the workbook.
pub(crate) fn find_name<'a>(book: &'a Workbook, sheet: SheetId, name: &str) -> Option<&'a crate::workbook::Name> {
    let fitting = |own: Option<SheetId>| book.names.iter().find(|n| n.sheet == own && same_name(&n.name, name));
    fitting(Some(sheet)).or_else(|| fitting(None))
}

impl Links {
    pub(super) fn build(all: Vec<(Place, Vec<(SheetId, Area)>, bool)>) -> Links {
        let mut links = Links::default();
        let (mut cells, mut areas) = (Vec::new(), Vec::new());
        for (place, needed, volatile) in all {
            if volatile {
                links.volatile.insert(place);
            }
            for (sheet, area) in needed {
                if area.first == area.last {
                    cells.push(((sheet, area.first), place));
                } else {
                    areas.push((sheet, area, place));
                }
            }
        }
        // From a list they are built much faster than one by one
        links.cells = cells.into_iter().collect();
        links.areas = areas.into_iter().collect();
        let mut last = None;
        for (sheet, area, _) in &links.areas {
            if last != Some((*sheet, *area)) {
                last = Some((*sheet, *area));
                match blocks(area) {
                    Some(list) => links.blocks.extend(list.map(|(r, c)| (*sheet, r, c, *area))),
                    None => {
                        links.wide.insert((*sheet, *area));
                    }
                }
            }
        }
        links
    }

    pub(super) fn add(&mut self, place: Place, needed: &[(SheetId, Area)], volatile: bool) {
        if volatile {
            self.volatile.insert(place);
        }
        for &(sheet, area) in needed {
            if area.first == area.last {
                self.cells.insert(((sheet, area.first), place));
            } else if self.areas.insert((sheet, area, place)) {
                match blocks(&area) {
                    Some(list) => self.blocks.extend(list.map(|(r, c)| (sheet, r, c, area))),
                    None => {
                        self.wide.insert((sheet, area));
                    }
                }
            }
        }
    }

    pub(super) fn remove(&mut self, place: Place, needed: &[(SheetId, Area)]) {
        self.volatile.remove(&place);
        for &(sheet, area) in needed {
            if area.first == area.last {
                self.cells.remove(&((sheet, area.first), place));
            } else if self.areas.remove(&(sheet, area, place)) && self.behind(sheet, area).next().is_none() {
                match blocks(&area) {
                    Some(list) => list.for_each(|(r, c)| {
                        self.blocks.remove(&(sheet, r, c, area));
                    }),
                    None => {
                        self.wide.remove(&(sheet, area));
                    }
                }
            }
        }
    }

    fn behind(&self, sheet: SheetId, area: Area) -> impl Iterator<Item = Place> + '_ {
        const FIRST: Place = (SheetId(0), At::new(0, 0));
        self.areas.range((sheet, area, FIRST)..).take_while(move |a| a.0 == sheet && a.1 == area).map(|a| a.2)
    }

    /// Finds the formulas that read a part of an area. `seen` holds the areas whose formulas
    /// were found before.
    pub(super) fn dependents(&self, sheet: SheetId, changed: Area, seen: &mut BTreeSet<(SheetId, Area)>, found: &mut Vec<Place>) {
        const FIRST: Place = (SheetId(0), At::new(0, 0));
        let mut row = changed.first.row;
        // Jumps over the columns that did not change
        while row <= changed.last.row {
            let from = ((sheet, At::new(row, changed.first.column)), FIRST);
            let mut next = None;
            for ((_, at), place) in self.cells.range(from..).take_while(|c| c.0 .0 == sheet && c.0 .1.row <= changed.last.row) {
                if at.row != row {
                    next = Some(at.row);
                    break;
                }
                if at.column > changed.last.column {
                    next = Some(row + 1);
                    break;
                }
                found.push(*place);
            }
            match next {
                Some(next) => row = next,
                None => break,
            }
        }
        let mut hit = |area: Area| {
            if area.common(&changed).is_some() && seen.insert((sheet, area)) {
                found.extend(self.behind(sheet, area));
            }
        };
        match blocks(&changed) {
            Some(list) => {
                for (r, c) in list {
                    let from = (sheet, r, c, Area { first: At::new(0, 0), last: At::new(0, 0) });
                    self.blocks.range(from..).take_while(|b| (b.0, b.1, b.2) == (sheet, r, c)).for_each(|b| hit(b.3));
                }
            }
            None => self.blocks.iter().filter(|b| b.0 == sheet).for_each(|b| hit(b.3)),
        }
        self.wide.iter().filter(|w| w.0 == sheet).for_each(|w| hit(w.1));
    }
}
