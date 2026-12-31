//! Works out which formats that follow the values count for a cell.
use crate::{calc::Key, edit::fits, formula::{Expr, Operator}, functions, place::{Area, At, Point}, sheet::{Look, Relation, Rule, Sheet, Stop, When}, style::Colour, value::Value, workbook::Workbook};
use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};

/// What the rules of a sheet need to know about all of their cells. It has to be made
/// again after each change of the workbook.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// Number of the rule in the sheet, the one that counts first is first
    rules: Vec<(usize, Fact)>,
}

#[derive(Clone, Debug)]
enum Fact {
    /// The cell alone is enough
    None,
    /// Everything from here on up, or from here on down
    From { limit: f64, up: bool },
    Mean(f64),
    Counts(BTreeMap<Key, u32>),
    /// Rising values, each with its colour
    Scale(Vec<(f64, Colour)>),
    Bar { low: f64, high: f64 },
    /// Never met, such as a formula that is unknown here
    Never,
}

/// The look of a cell after all rules.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub look: Look,
    pub bar: Option<Bar>,
}

/// A bar behind the number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    /// Part of the cell from 0 to 1
    pub length: f64,
    pub colour: Colour,
}

impl Facts {
    pub fn new(book: &Workbook, sheet: &Sheet) -> Facts {
        let mut order: Vec<usize> = (0..sheet.rules.len()).collect();
        order.sort_by_key(|&n| sheet.rules[n].order);
        Facts { rules: order.into_iter().map(|n| (n, fact(book, sheet, &sheet.rules[n]))).collect() }
    }
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
    /// `None` when the cell looks as its style says.
    pub fn look(&self, book: &Workbook, sheet: &Sheet, at: At) -> Option<Found> {
        let mut found: Option<Found> = None;
        for (number, fact) in &self.rules {
            let Some(rule) = sheet.rules.get(*number).filter(|r| r.areas.iter().any(|a| a.contains(at))) else { continue };
            let value = sheet.value(at);
            match fact {
                Fact::Scale(stops) => {
                    if let (Value::Number(n), Some(found)) = (value, Some(&mut found)) {
                        let look = &mut found.get_or_insert_default().look;
                        look.fill = look.fill.or(between(stops, *n));
                    }
                    continue;
                }
                Fact::Bar { low, high } => {
                    if let (Value::Number(n), When::Bar { colour, .. }) = (value, &rule.when) {
                        let part = if high > low { ((n - low) / (high - low)).clamp(0.0, 1.0) } else { 0.5 };
                        found.get_or_insert_default().bar.get_or_insert(Bar { length: 0.1 + 0.8 * part, colour: *colour });
                    }
                    continue;
                }
                _ => {}
            }
            if meets(book, sheet, rule, fact, at, value) {
                add(&mut found.get_or_insert_default().look, &rule.look);
                if rule.stop {
                    break;
                }
            }
        }
        found
    }
}

/// What an earlier rule set stays.
fn add(look: &mut Look, more: &Look) {
    look.bold = look.bold.or(more.bold);
    look.italic = look.italic.or(more.italic);
    look.underline = look.underline.or(more.underline);
    look.strike = look.strike.or(more.strike);
    look.colour = look.colour.or(more.colour);
    look.fill = look.fill.or(more.fill);
    look.borders = look.borders.or(more.borders);
    look.format = look.format.take().or_else(|| more.format.clone());
}

fn corner(rule: &Rule) -> At {
    rule.areas.first().map_or(At::new(0, 0), |a| a.first)
}

fn fact(book: &Workbook, sheet: &Sheet, rule: &Rule) -> Fact {
    let known = |f: &crate::Formula| !f.frozen && f.tree().is_some();
    match &rule.when {
        When::Is(relation, list) => {
            let enough = list.len() >= if matches!(relation, Relation::Between | Relation::Outside) { 2 } else { 1 };
            if enough && list.iter().all(known) { Fact::None } else { Fact::Never }
        }
        When::Formula(f) => if known(f) { Fact::None } else { Fact::Never },
        When::Text(..) => Fact::None,
        When::Top { count, largest, percent } => {
            let list = numbers(sheet, rule);
            let count = if *percent { (list.len() * *count as usize / 100).max(1) } else { *count as usize }.min(list.len());
            if count == 0 {
                return Fact::Never;
            }
            Fact::From { limit: if *largest { list[list.len() - count] } else { list[count - 1] }, up: *largest }
        }
        When::Average { .. } => {
            let list = numbers(sheet, rule);
            if list.is_empty() { Fact::Never } else { Fact::Mean(functions::sum(&list) / list.len() as f64) }
        }
        When::Twice | When::Once => {
            let mut counts = BTreeMap::new();
            each(rule, sheet, &mut |value| if let Some(key) = Key::of(value) {
                *counts.entry(key).or_insert(0) += 1;
            });
            Fact::Counts(counts)
        }
        When::Scale(stops) => {
            let list = numbers(sheet, rule);
            let found: Option<Vec<(f64, Colour)>> = stops.iter().map(|(stop, colour)| Some((place(book, sheet, rule, &list, stop)?, *colour))).collect();
            found.filter(|f| !f.is_empty()).map_or(Fact::Never, Fact::Scale)
        }
        When::Bar { low, high, .. } => {
            let list = numbers(sheet, rule);
            let ends = place(book, sheet, rule, &list, low).zip(place(book, sheet, rule, &list, high));
            ends.map_or(Fact::Never, |(low, high)| Fact::Bar { low, high })
        }
    }
}

/// Every cell of the rule once, also where its areas cover each other.
fn each(rule: &Rule, sheet: &Sheet, visit: &mut dyn FnMut(&Value)) {
    for (nth, area) in rule.areas.iter().enumerate() {
        for (at, cell) in sheet.cells(*area) {
            if !rule.areas[..nth].iter().any(|a: &Area| a.contains(at)) {
                visit(&cell.value);
            }
        }
    }
}

fn numbers(sheet: &Sheet, rule: &Rule) -> Vec<f64> {
    let mut list = Vec::new();
    each(rule, sheet, &mut |value| if let Value::Number(n) = value {
        list.push(*n);
    });
    list.sort_unstable_by(f64::total_cmp);
    list
}

/// The value of a stop. `list` is sorted.
fn place(book: &Workbook, sheet: &Sheet, rule: &Rule, list: &[f64], stop: &Stop) -> Option<f64> {
    let (low, high) = (*list.first()?, *list.last()?);
    Some(match stop {
        Stop::Lowest => low,
        Stop::Highest => high,
        Stop::Number(n) => *n,
        Stop::Percent(p) => low + (high - low) * p / 100.0,
        Stop::Percentile(p) => functions::part(list, (p / 100.0).clamp(0.0, 1.0)),
        Stop::Formula(f) => match book.answer(sheet.id(), corner(rule), f.tree().filter(|_| !f.frozen)?) {
            Value::Number(n) => n,
            _ => return None,
        },
    })
}

fn between(stops: &[(f64, Colour)], n: f64) -> Option<Colour> {
    let after = stops.iter().position(|s| n < s.0);
    let (low, high) = match after {
        Some(0) => return Some(stops[0].1),
        Some(after) => (stops[after - 1], stops[after]),
        None => return stops.last().map(|s| s.1),
    };
    let part = (n - low.0) / (high.0 - low.0);
    let mix = |shift: u32| {
        let (a, b) = ((low.1.rgb >> shift & 255) as f64, (high.1.rgb >> shift & 255) as f64);
        (libm::round(a + (b - a) * part) as u32) << shift
    };
    Some(Colour::rgb(mix(16) | mix(8) | mix(0)))
}

fn meets(book: &Workbook, sheet: &Sheet, rule: &Rule, fact: &Fact, at: At, value: &Value) -> bool {
    let from = corner(rule);
    let moved = |f: &crate::Formula| f.tree().map(|t| t.copied(at.row as i64 - from.row as i64, at.column as i64 - from.column as i64));
    match (&rule.when, fact) {
        (_, Fact::Never) => false,
        (When::Is(relation, list), _) => {
            // The same comparison as in a formula, so that empty cells and texts count alike
            let is = |how: Operator, nth: usize| {
                let Some(other) = moved(&list[nth]) else { return false };
                let tree = Expr::Two(how, Expr::Cell(None, Point::free(at)).into(), Expr::Paren(other.into()).into());
                book.answer(sheet.id(), at, &tree) == Value::Bool(true)
            };
            // The two limits may stand the other way round
            let inside = || is(Operator::GreaterEqual, 0) && is(Operator::LessEqual, 1) || is(Operator::GreaterEqual, 1) && is(Operator::LessEqual, 0);
            match relation {
                Relation::Equal => is(Operator::Equal, 0),
                Relation::Not => is(Operator::Not, 0),
                Relation::Less => is(Operator::Less, 0),
                Relation::LessEqual => is(Operator::LessEqual, 0),
                Relation::Greater => is(Operator::Greater, 0),
                Relation::GreaterEqual => is(Operator::GreaterEqual, 0),
                Relation::Between => inside(),
                Relation::Outside => !matches!(value, Value::Error(_)) && !inside(),
            }
        }
        (When::Formula(f), _) => match moved(f).map(|tree| book.answer(sheet.id(), at, &tree)) {
            Some(Value::Bool(yes)) => yes,
            Some(Value::Number(n)) => n != 0.0,
            _ => false,
        },
        (When::Text(how, wanted), _) => {
            let text = match value {
                Value::Error(_) => return false,
                other => crate::show::value(book, other, "General", book.locale.language).text,
            };
            fits(value, &text, *how, &Value::Text(Arc::clone(wanted)))
        }
        (_, Fact::From { limit, up }) => matches!(value, Value::Number(n) if if *up { n >= limit } else { n <= limit }),
        (When::Average { above }, Fact::Mean(mean)) => matches!(value, Value::Number(n) if if *above { n > mean } else { n < mean }),
        (when, Fact::Counts(counts)) => Key::of(value).and_then(|key| counts.get(&key)).is_some_and(|&n| (n > 1) == matches!(when, When::Twice)),
        _ => false,
    }
}
