//! Formats that follow the values: new ones, changed ones, and those that go.
use super::{meaning, Document, Meaning};
use crate::{formula::{Expr, Formula, Grammar, Wrong}, place::{Area, At}, sheet::{Rule, SheetId}, workbook::Workbook};
use alloc::{boxed::Box, sync::Arc};

/// What was typed as the other side of a comparison, as in a cell: a number, a date, a
/// text or a formula after `=`. `None` if nothing was typed.
pub fn operand(book: &Workbook, sheet: SheetId, text: &str, grammar: Grammar) -> Result<Option<Formula>, Wrong> {
    let quoted = text.strip_prefix('\'');
    let tree = match quoted.map_or_else(|| meaning(book, sheet, text, grammar), |_| Ok(Meaning::Text))? {
        Meaning::Empty => return Ok(None),
        Meaning::Number(n, _) if n < 0.0 => Expr::Minus(Box::new(Expr::Number(-n))),
        Meaning::Number(n, _) => Expr::Number(n),
        Meaning::Bool(value) => Expr::Bool(value),
        Meaning::Error(error) => Expr::Error(error),
        Meaning::Text => Expr::Text(Arc::from(quoted.unwrap_or(text))),
        Meaning::Formula(formula) => return Ok(Some(formula)),
    };
    Ok(Some(Formula::new(tree)))
}

/// The cell that the formulas of a rule for these areas are written for.
pub fn corner(areas: &[Area]) -> At {
    areas.iter().map(|a| a.first).min().unwrap_or(At::new(0, 0))
}

impl Document {
    /// A new rule counts before all others. Its formulas are written for [`corner`].
    pub fn add_rule(&mut self, sheet: SheetId, mut rule: Rule) {
        rule.areas.sort_by_key(|a| a.first);
        let Some(shown) = rule.areas.first().copied() else { return };
        self.change_sheet(sheet, shown, &mut |s| {
            s.rules.sort_by_key(|r| r.order);
            s.rules.insert(0, rule.clone());
            (1..).zip(&mut s.rules).for_each(|(order, rule)| rule.order = order);
        });
    }
    /// Puts a rule in the place of another one. Cells and order stay.
    pub fn change_rule(&mut self, sheet: SheetId, number: usize, rule: Rule) {
        let Some(shown) = self.book.sheet(sheet).and_then(|s| s.rules.get(number)?.areas.first().copied()) else { return };
        self.change_sheet(sheet, shown, &mut |s| {
            let old = &s.rules[number];
            s.rules[number] = Rule { areas: old.areas.clone(), order: old.order, stop: old.stop, ..rule.clone() };
        });
    }
    pub fn delete_rule(&mut self, sheet: SheetId, number: usize) {
        let Some(shown) = self.book.sheet(sheet).and_then(|s| s.rules.get(number)?.areas.first().copied()) else { return };
        self.change_sheet(sheet, shown, &mut |s| {
            s.rules.remove(number);
        });
    }
}
