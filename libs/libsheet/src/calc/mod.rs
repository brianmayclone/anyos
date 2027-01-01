//! Keeps the results right. After a change only the formulas behind it are calculated.
//! A formula that needs an old result waits on a list until that one is right, so long
//! chains need no deep stack. A formula that waits for itself is a circle.
mod criteria;
mod links;
mod machine;
mod operand;

pub(crate) use criteria::{fits, has_pattern, search, Criterion};
pub(crate) use links::find_name;
pub use links::{Links, Place};
pub(crate) use machine::{add, compare, near, power, Answer, Fail, Key, Machine, Search};
pub(crate) use operand::{Arg, Array};

use crate::{formula::{Expr, Formula}, place::{Area, At}, sheet::{SheetId, State}, value::{Error, Value}, workbook::Workbook};
use alloc::{collections::{BTreeMap, BTreeSet}, vec::Vec};

impl Workbook {
    /// Learns all links again, after loading and after changes that move many cells.
    pub(crate) fn link_all(&mut self) {
        let (mut all, mut arrays) = (Vec::new(), BTreeMap::new());
        for sheet in &self.sheets {
            for (row, r) in sheet.rows() {
                for (column, cell) in r.cells() {
                    if let Some(formula) = &cell.formula {
                        let place = (sheet.id(), At::new(row, *column));
                        if let Some(area) = formula.array {
                            arrays.insert(place, area);
                        }
                        let (needed, volatile) = links::needs(self, sheet.id(), formula);
                        all.push((place, needed, volatile));
                    }
                }
            }
        }
        self.links = Links::build(all);
        self.links.arrays = arrays;
    }

    /// Every formula, also those whose results seem right.
    pub fn calculate_all(&mut self) {
        let mut all = Vec::new();
        for sheet in &self.sheets {
            all.extend(sheet.cells(Area::all()).filter(|c| c.1.formula.is_some()).map(|c| (sheet.id(), c.0)));
        }
        self.calculate(all);
    }

    /// What depends on the time or on chance.
    pub fn calculate_volatile(&mut self) {
        self.changed(&[]);
    }

    /// Links a formula that was just put into a cell.
    pub(crate) fn link(&mut self, place: Place) {
        let Some(formula) = self.formula(place).cloned() else { return };
        if let Some(area) = formula.array {
            self.links.arrays.insert(place, area);
        }
        let (needed, volatile) = links::needs(self, place.0, &formula);
        self.links.add(place, &needed, volatile);
    }

    /// Before a formula is taken out of a cell.
    pub(crate) fn unlink(&mut self, place: Place) {
        let Some(formula) = self.formula(place).cloned() else { return };
        self.links.arrays.remove(&place);
        let (needed, _) = links::needs(self, place.0, &formula);
        self.links.remove(place, &needed);
    }

    fn formula(&self, place: Place) -> Option<&Formula> {
        self.sheet(place.0)?.cell(place.1)?.formula.as_deref()
    }

    /// Calculates everything behind some changed areas. The formulas inside them as well.
    pub(crate) fn changed(&mut self, areas: &[(SheetId, Area)]) {
        let mut seen = BTreeSet::new();
        let mut old: BTreeSet<Place> = self.links.volatile.clone();
        let mut next: Vec<(SheetId, Area)> = areas.to_vec();
        for &(id, area) in areas {
            if let Some(sheet) = self.sheet(id) {
                old.extend(sheet.cells(area).filter(|c| c.1.formula.is_some()).map(|c| (id, c.0)));
            }
        }
        next.extend(together(old.iter().copied().collect()));
        while !next.is_empty() {
            let mut found = Vec::new();
            for (sheet, area) in next.drain(..) {
                self.links.dependents(sheet, area, &mut seen, &mut found);
            }
            found.retain(|place| old.insert(*place));
            // An array formula changes its whole area
            next.extend(found.iter().filter_map(|place| Some((place.0, *self.links.arrays.get(place)?))));
            next.extend(together(found));
        }
        self.calculate(old.into_iter().collect());
    }

    fn calculate(&mut self, places: Vec<Place>) {
        let mut old = 0usize;
        for &(id, at) in &places {
            if let Some(cell) = self.sheet_mut(id).and_then(|s| s.existing(at)) {
                if cell.formula.as_ref().is_some_and(|f| !f.frozen) && !cell.state.is_due() {
                    cell.state = State::Old;
                    old += 1;
                }
            }
        }
        // The cells that an array formula fills wait for it as well
        for ((id, _), area) in self.links.arrays.clone() {
            let Some(sheet) = self.sheet_mut(id) else { continue };
            if sheet.existing(area.first).is_some_and(|c| c.state == State::Old) {
                for at in area.cells().skip(1) {
                    sheet.cell_mut(at).state = State::Old;
                    old += 1;
                }
            }
        }
        let mut search = Search::default();
        let mut waiting: Vec<Place> = Vec::new();
        for place in places {
            waiting.push(place);
            while let Some(&asked) = waiting.last() {
                let place = self.owner(asked);
                let Some(cell) = self.sheet_mut(place.0).and_then(|s| s.existing(place.1)) else {
                    waiting.pop();
                    continue;
                };
                if !cell.state.is_due() {
                    waiting.pop();
                    continue;
                }
                cell.state = State::Busy;
                let mut needed = Vec::new();
                match self.evaluate(place, old, &mut search, &mut needed) {
                    Some(result) => {
                        old -= self.store(place, result);
                        waiting.pop();
                    }
                    None => {
                        let busy = needed.iter().map(|n| self.owner(*n)).find(|n| self.state(*n) == State::Busy);
                        if let Some(first) = busy {
                            // Everything that waits since then is part of the circle
                            let start = waiting.iter().rposition(|w| self.owner(*w) == first).unwrap_or(0);
                            for asked in waiting.split_off(start) {
                                let member = self.owner(asked);
                                if self.state(member) == State::Busy {
                                    old -= if self.repeats.is_some() && self.has_result(member) { self.keep(member) } else { self.store(member, Arg::One(Value::Error(Error::Circle))) };
                                }
                            }
                        } else {
                            waiting.extend(needed);
                        }
                    }
                }
            }
        }
        self.seed = search.random;
    }

    fn state(&self, place: Place) -> State {
        self.sheet(place.0).and_then(|s| s.cell(place.1)).map_or(State::Right, |c| c.state)
    }

    /// The cell with the formula, if another one fills this cell.
    fn owner(&self, place: Place) -> Place {
        let Some(cell) = self.sheet(place.0).and_then(|s| s.cell(place.1)) else { return place };
        if cell.formula.is_some() || !cell.state.is_due() {
            return place;
        }
        self.links.arrays.iter().find(|((sheet, _), area)| *sheet == place.0 && area.contains(place.1)).map_or(place, |(owner, _)| *owner)
    }

    /// `None`: other cells have to be calculated first, they are in `needed`.
    fn evaluate(&self, place: Place, old: usize, search: &mut Search, needed: &mut Vec<Place>) -> Option<Arg> {
        let formula = self.formula(place)?;
        let Some(tree) = formula.tree() else { return Some(Arg::One(self.sheet(place.0)?.value(place.1).clone())) };
        if search.random == 0 {
            search.random = self.seed.max(1);
        }
        let mut machine = Machine::new(self, place, formula.array.is_some(), old > 0, search, needed);
        let result = machine.evaluate(tree).and_then(|arg| if formula.array.is_some() { machine.array(&arg).map(|a| Arg::Many(a.into())) } else { machine.value(&arg).map(Arg::One) });
        match result {
            Ok(arg) => Some(arg),
            Err(Fail::Error(error)) => Some(Arg::One(Value::Error(error))),
            Err(Fail::Wait) => None,
        }
    }

    /// Numbers that were typed lose the digits that nobody sees, if the workbook wants that.
    pub(crate) fn round_typed(&mut self) {
        if !self.as_shown {
            return;
        }
        for sheet in &mut self.sheets {
            let typed: Vec<At> = sheet.cells(Area::all()).filter(|c| c.1.formula.is_none() && matches!(c.1.value, Value::Number(_))).map(|c| c.0).collect();
            for at in typed {
                sheet.cell_mut(at).round(&self.styles);
            }
        }
    }

    /// Whether a cell has a result that the steps of another program could have given.
    fn has_result(&self, place: Place) -> bool {
        self.sheet(place.0).is_some_and(|s| !matches!(s.value(place.1), Value::Empty | Value::Error(Error::Circle)))
    }

    /// Leaves the last result. The steps to a better one depend on the order of the cells,
    /// and a guess would look like a result. Returns how many cells are done now.
    fn keep(&mut self, place: Place) -> usize {
        let Some(sheet) = self.sheet_mut(place.0) else { return 0 };
        let area = sheet.cell(place.1).and_then(|c| c.formula.as_ref()).and_then(|f| f.array).unwrap_or(Area::cell(place.1));
        let mut done = 0;
        for at in area.cells() {
            let cell = sheet.cell_mut(at);
            done += cell.state.is_due() as usize;
            cell.state = State::Kept;
        }
        done
    }

    /// Returns how many cells are right now.
    fn store(&mut self, place: Place, result: Arg) -> usize {
        let (styles, as_shown) = (&self.styles, self.as_shown);
        let Some(sheet) = self.sheets.iter_mut().find(|s| s.id() == place.0) else { return 0 };
        let Some(cell) = sheet.existing(place.1) else { return 0 };
        let area = cell.formula.as_ref().and_then(|f| f.array).unwrap_or(Area::cell(place.1));
        // An empty cell that a formula shows is a zero
        let shown = |value: Value| if value.is_empty() { Value::Number(0.0) } else { value };
        let mut done = 0;
        for at in area.cells() {
            let value = match &result {
                Arg::One(value) => value.clone(),
                Arg::Many(array) => array.spread(at.row - area.first.row, at.column - area.first.column),
                _ => Value::Error(Error::Value),
            };
            let cell = sheet.cell_mut(at);
            cell.value = shown(value);
            if as_shown {
                cell.round(styles);
            }
            done += cell.state.is_due() as usize;
            cell.state = State::Right;
        }
        done
    }

    /// Calculates a formula that stands in no cell: for conditional formats, validation,
    /// charts and names. `at` is the cell that relative references and ROW() mean.
    pub fn answer(&self, sheet: SheetId, at: At, tree: &Expr) -> Value {
        let (mut search, mut needed) = (Search { random: self.seed.max(1), ..Search::default() }, Vec::new());
        let mut machine = Machine::new(self, (sheet, at), false, false, &mut search, &mut needed);
        match machine.evaluate(tree).and_then(|arg| machine.value(&arg)) {
            Ok(value) => value,
            Err(Fail::Error(error)) => Value::Error(error),
            Err(Fail::Wait) => Value::Empty,
        }
    }

    /// The values of a reference such as `Sheet1!A1:A9`, row by row, for charts.
    pub fn values(&self, sheet: SheetId, tree: &Expr) -> Vec<(Option<Place>, Value)> {
        const MOST: usize = 100_000;
        let (mut search, mut needed) = (Search { random: 1, ..Search::default() }, Vec::new());
        let mut machine = Machine::new(self, (sheet, At::new(0, 0)), true, false, &mut search, &mut needed);
        let areas = match machine.evaluate(tree) {
            Ok(Arg::Area(id, area)) => alloc::vec![(id, area)],
            Ok(Arg::Areas(list)) => list,
            Ok(Arg::Many(array)) => return array.values.iter().take(MOST).map(|v| (None, v.clone())).collect(),
            Ok(Arg::One(value)) => return alloc::vec![(None, value)],
            _ => return Vec::new(),
        };
        let mut found = Vec::new();
        for (id, area) in areas {
            let Some(sheet) = self.sheet(id) else { continue };
            let Some(area) = sheet.used().and_then(|u| u.with(&Area::cell(area.first)).common(&area)) else { continue };
            found.extend(area.cells().take(MOST - found.len().min(MOST)).map(|at| (Some((id, at)), sheet.value(at).clone())));
        }
        found
    }
}

/// Cells below each other become one area.
fn together(mut places: Vec<Place>) -> Vec<(SheetId, Area)> {
    places.sort_unstable_by_key(|(sheet, at)| (*sheet, at.column, at.row));
    let mut areas: Vec<(SheetId, Area)> = Vec::new();
    for (sheet, at) in places {
        match areas.last_mut() {
            Some((id, area)) if *id == sheet && area.last.column == at.column && area.last.row + 1 == at.row => area.last.row = at.row,
            _ => areas.push((sheet, Area::cell(at))),
        }
    }
    areas
}
