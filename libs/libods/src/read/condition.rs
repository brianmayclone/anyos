//! Conditions as text: `cell-content()>5`, `formula-is(…)`.
use super::{styles::Styles, units::colour};
use crate::formula::to_excel;
use alloc::{format, string::String, sync::Arc, vec::Vec};
use libopc::{xml::{Event, Reader, Tag}, Error};
use libsheet::{formula::{self, Body, File}, sheet::{Allow, Compare, Relation, Rule, Stop, When}, style::Colour, Area, At, Formula, Grammar, SheetId, Workbook};

/// Where a formula stands, and how far it has to move so that it fits its area.
pub struct Home<'a> {
    pub book: &'a Workbook,
    pub sheet: SheetId,
    pub down: i64,
    pub right: i64,
    /// The cell that formulas are written for
    pub base: At,
}

impl Home<'_> {
    fn formula(&self, text: &str) -> Formula {
        let formula = read_formula(self.book, self.sheet, &format!("of:={text}"));
        if (self.down, self.right) == (0, 0) { formula } else { formula.copied(self.down, self.right) }
    }
    fn formulas(&self, parts: &[&str]) -> Vec<Formula> {
        parts.iter().map(|part| self.formula(part)).collect()
    }
}

/// Reads the text of `table:formula`. What cannot be read stays as it is.
pub fn read_formula(book: &Workbook, sheet: SheetId, text: &str) -> Formula {
    match to_excel(text) {
        Some(excel) => formula::read_or_keep(book, sheet, &excel, Grammar::ENGLISH),
        None => Formula { body: Body::Raw(Arc::from(text), Grammar { file: File::Ods, ..Grammar::ENGLISH }), array: None, frozen: true },
    }
}

/// `[$Sheet.A1:.B2]` or the same without brackets.
pub fn address(book: &Workbook, sheet: SheetId, text: &str) -> Option<(SheetId, Area)> {
    formula::read_area(book, sheet, &to_excel(&format!("of:=[{}]", text.trim()))?, Grammar::ENGLISH)
}

/// `name(one;two)` gives its arguments. Commas divide as well, outside of brackets and quotes.
fn arguments<'a>(text: &'a str, name: &str) -> Option<Vec<&'a str>> {
    let inside = text.trim().strip_prefix(name)?.trim_start().strip_prefix('(')?.strip_suffix(')')?;
    let (mut depth, mut quoted, mut start) = (0i32, None, 0);
    let mut parts = Vec::new();
    for (at, letter) in inside.char_indices() {
        match (quoted, letter) {
            (Some(quote), _) if quote == letter => quoted = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quoted = Some(letter),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
            }
            (None, ',' | ';') if depth == 0 => {
                parts.push(inside[start..at].trim());
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(inside[start..].trim());
    (depth == 0 && quoted.is_none()).then_some(parts)
}

/// `>=3` or `!=3`
fn relation(text: &str) -> Option<(Relation, &str)> {
    let text = text.trim();
    [("<=", Relation::LessEqual), (">=", Relation::GreaterEqual), ("!=", Relation::Not), ("<>", Relation::Not), ("<", Relation::Less), (">", Relation::Greater), ("=", Relation::Equal)]
        .into_iter()
        .find_map(|(sign, relation)| Some((relation, text.strip_prefix(sign)?.trim())))
}

/// `"text"` without its quotes.
fn unquoted(text: &str) -> Option<String> {
    Some(text.trim().strip_prefix('"')?.strip_suffix('"')?.replace("\"\"", "\""))
}

/// The condition of a `table:content-validation`.
pub fn allow(text: &str, home: &Home) -> Option<Allow> {
    let text = text.trim();
    let text = ["of:", "oooc:", "msoxl:"].iter().find_map(|p| text.strip_prefix(p)).unwrap_or(text);
    if let Some(parts) = arguments(text, "cell-content-is-in-list") {
        return Some(match parts.iter().map(|part| unquoted(part).map(|t| Arc::from(&*t))).collect::<Option<Vec<_>>>() {
            Some(list) => Allow::List(list),
            None => Allow::ListFrom(home.formula(parts.first()?)),
        });
    }
    if let Some(inside) = text.strip_prefix("is-true-formula(").and_then(|t| t.strip_suffix(')')) {
        return Some(Allow::Formula(home.formula(inside)));
    }
    let compare = |text: &str, value: &str| -> Option<(Relation, Vec<Formula>)> {
        for (name, relation) in [("-is-between", Relation::Between), ("-is-not-between", Relation::Outside)] {
            if let Some(parts) = arguments(text, &format!("{value}{name}")).filter(|p| p.len() == 2) {
                return Some((relation, home.formulas(&parts)));
            }
        }
        let (relation, value) = relation(text.strip_prefix(value)?.strip_prefix("()")?)?;
        Some((relation, Vec::from([home.formula(value)])))
    };
    if let Some((relation, formulas)) = compare(text, "cell-content-text-length") {
        return Some(Allow::Length(relation, formulas));
    }
    let (kind, rest) = text.split_once("()")?;
    let make: fn(Relation, Vec<Formula>) -> Allow = match kind {
        "cell-content-is-whole-number" => Allow::Whole,
        "cell-content-is-decimal-number" => Allow::Decimal,
        "cell-content-is-date" => Allow::Date,
        "cell-content-is-time" => Allow::Time,
        _ => return None,
    };
    let (relation, formulas) = compare(rest.trim().strip_prefix("and")?.trim(), "cell-content")?;
    Some(make(relation, formulas))
}

/// The value of a `calcext:condition`.
fn when(text: &str, home: &Home) -> Option<When> {
    let text = text.trim();
    if let Some((relation, value)) = relation(text) {
        return Some(When::Is(relation, Vec::from([home.formula(value)])));
    }
    for (name, relation) in [("between", Relation::Between), ("not-between", Relation::Outside)] {
        if let Some(parts) = arguments(text, name).filter(|p| p.len() == 2) {
            return Some(When::Is(relation, home.formulas(&parts)));
        }
    }
    if let Some(inside) = text.strip_prefix("formula-is(").and_then(|t| t.strip_suffix(')')) {
        return Some(When::Formula(home.formula(inside)));
    }
    for (name, compare) in [("begins-with", Compare::Begins), ("ends-with", Compare::Ends), ("contains-text", Compare::Contains), ("not-contains-text", Compare::Lacks)] {
        // Quotes inside of the text are not doubled by everybody, so there is no looking for its end.
        if let Some(inside) = text.strip_prefix(name).and_then(|t| t.strip_prefix('(')).and_then(|t| t.strip_suffix(')')) {
            return Some(When::Text(compare, Arc::from(&*unquoted(inside)?)));
        }
    }
    for (name, largest, percent) in [("top-elements", true, false), ("bottom-elements", false, false), ("top-percent", true, true), ("bottom-percent", false, true)] {
        if let Some(parts) = arguments(text, name) {
            return Some(When::Top { count: parts.first()?.parse().ok()?, largest, percent });
        }
    }
    for (name, function) in [("is-error", "ISERROR([.@])"), ("is-no-error", "NOT(ISERROR([.@]))")] {
        if text == name {
            return Some(When::Formula(home.formula(&function.replace('@', &format!("{}", home.base)))));
        }
    }
    Some(match text {
        "duplicate" => When::Twice,
        "unique" => When::Once,
        "above-average" => When::Average { above: true },
        "below-average" => When::Average { above: false },
        _ => return None,
    })
}

fn stop(tag: &Tag, home: &Home) -> Option<Stop> {
    let value = tag.attr("calcext", "value").unwrap_or("");
    let number = || value.trim().parse::<f64>().ok().filter(|n| n.is_finite());
    Some(match tag.attr("calcext", "type")? {
        "minimum" | "auto-minimum" => Stop::Lowest,
        "maximum" | "auto-maximum" => Stop::Highest,
        "number" => Stop::Number(number()?),
        "percent" => Stop::Percent(number()?),
        "percentile" => Stop::Percentile(number()?),
        "formula" => Stop::Formula(home.formula(value)),
        _ => return None,
    })
}

/// Reads one `calcext:conditional-format`. `false`: something in it is not known.
pub fn rules(tag: &Tag, reader: &mut Reader, book: &Workbook, sheet: SheetId, styles: &Styles, rules: &mut Vec<Rule>) -> Result<bool, Error> {
    let areas: Vec<Area> = split(tag.attr("calcext", "target-range-address").unwrap_or("")).iter().filter_map(|part| address(book, sheet, part)).map(|(_, area)| area).collect();
    let first = areas.first().map_or(At::default(), |area| area.first);
    let outside = reader.depth() - 1;
    let mut known = !areas.is_empty();
    let before = rules.len();
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        let base = tag.attr("calcext", "base-cell-address").and_then(|text| address(book, sheet, text)).map_or(first, |(_, area)| area.first);
        let home = Home { book, sheet, down: i64::from(first.row) - i64::from(base.row), right: i64::from(first.column) - i64::from(base.column), base };
        let (when, look) = match tag.key() {
            ("calcext", "condition") => {
                let look = tag.attr("calcext", "apply-style-name").map(|name| styles.look(name)).unwrap_or_default();
                (when(tag.attr("calcext", "value").unwrap_or(""), &home), look)
            }
            ("calcext", "color-scale") => {
                let stops = entries(reader, &home)?.into_iter().map(|(stop, own)| Some((stop?, own?))).collect::<Option<Vec<_>>>();
                (stops.filter(|s| s.len() >= 2).map(When::Scale), Default::default())
            }
            ("calcext", "data-bar") => {
                let own = tag.attr("calcext", "positive-color").and_then(colour).map(Colour::rgb);
                let mut stops = entries(reader, &home)?.into_iter().map(|(stop, _)| stop);
                let ends = (stops.next().flatten(), stops.next().flatten(), own);
                (if let (Some(low), Some(high), Some(colour)) = ends { Some(When::Bar { low, high, colour }) } else { None }, Default::default())
            }
            _ => {
                reader.skip()?;
                (None, Default::default())
            }
        };
        match when {
            Some(when) => rules.push(Rule { areas: areas.clone(), when, look, order: rules.len() as i32 + 1, stop: false }),
            None => known = false,
        }
    }
    // The first condition that is met counts, the others are not looked at.
    if let Some((_, others)) = rules[before..].split_last_mut() {
        others.iter_mut().for_each(|rule| rule.stop = true);
    }
    Ok(known)
}

fn entries(reader: &mut Reader, home: &Home) -> Result<Vec<(Option<Stop>, Option<Colour>)>, Error> {
    let outside = reader.depth() - 1;
    let mut all = Vec::new();
    while reader.depth() > outside {
        if let Event::Start(tag) = reader.next()? {
            all.push((stop(&tag, home), tag.attr("calcext", "color").and_then(colour).map(Colour::rgb)));
        }
    }
    Ok(all)
}

/// Addresses with spaces between them. Names of sheets may have spaces as well.
pub fn split(text: &str) -> Vec<&str> {
    let mut quoted = false;
    let parts = text.split(|c| {
        quoted ^= c == '\'';
        c == ' ' && !quoted
    });
    parts.filter(|part| !part.is_empty()).take(65_536).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_are_a_condition() {
        let mut book = Workbook::new();
        let sheet = book.add_sheet("A").unwrap();
        // Written for B2, used from B4
        let home = Home { book: &book, sheet, down: 2, right: 0, base: At::new(1, 1) };
        for (text, expected) in [("is-error", "ISERROR(B4)"), ("is-no-error", "NOT(ISERROR(B4))")] {
            let Some(When::Formula(formula)) = when(text, &home) else { panic!("{text}") };
            let wanted = formula::read_or_keep(&book, sheet, expected, Grammar::ENGLISH);
            assert_eq!(format!("{:?}", formula.body), format!("{:?}", wanted.body));
        }
    }
}
