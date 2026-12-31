//! Conditional formats and rules for what may be typed.
use super::{sheet::Place, styles::Styles, tag::{areas, flag, number}, NAMES};
use alloc::{format, string::String, sync::Arc, vec::Vec};
use libopc::{xml::{Event, Reader, Tag}, Error};
use libsheet::{formula, sheet::{Allow, Compare, Relation, Rule, Stop, Validation, When}, style::Colour, Area, Formula, Grammar};

/// Reads a `conditionalFormatting`. Rules that the model does not know come back as XML.
pub fn read(tag: &Tag, reader: &mut Reader, place: &Place, styles: &Styles, rules: &mut Vec<Rule>) -> Result<Vec<String>, Error> {
    let sqref = tag.attr("", "sqref").unwrap_or("");
    let areas = areas(sqref);
    let outside = reader.depth() - 1;
    let mut unknown = Vec::new();
    while reader.depth() > outside {
        let Event::Start(tag) = reader.next()? else { continue };
        if tag.key() != ("x", "cfRule") {
            reader.skip()?;
            continue;
        }
        let xml = reader.capture()?;
        match rule(&xml, place, styles, &areas)? {
            Some(rule) => rules.push(rule),
            None => unknown.push(format!("<conditionalFormatting xmlns=\"{}\" sqref=\"{sqref}\">{xml}</conditionalFormatting>", NAMES[0].1)),
        }
    }
    Ok(unknown)
}

/// The parts inside a rule.
#[derive(Default)]
struct Inside {
    formulas: Vec<String>,
    stops: Vec<(String, String)>,
    colours: Vec<Option<Colour>>,
    has: Vec<String>,
}

fn rule(xml: &str, place: &Place, styles: &Styles, areas: &[Area]) -> Result<Option<Rule>, Error> {
    let mut reader = Reader::new(xml, NAMES);
    let Event::Start(tag) = reader.next()? else { return Err(Error::Damaged) };
    let mut inside = Inside::default();
    while let Some(event) = reader.more()? {
        let Event::Start(tag) = event else { continue };
        match tag.key() {
            ("x", "formula") => inside.formulas.push(reader.text()?),
            ("x", "cfvo") => inside.stops.push((tag.attr("", "type").unwrap_or("").into(), tag.attr("", "val").unwrap_or("").into())),
            ("x", "color") => inside.colours.push(styles.palette.colour(&tag)),
            ("x", "extLst") => reader.skip()?,
            (_, name) => inside.has.push(name.into()),
        }
    }
    let Some(when) = when(&tag, &inside, place) else { return Ok(None) };
    Ok(Some(Rule {
        areas: areas.into(),
        when,
        look: number(&tag, "dxfId").and_then(|n: usize| styles.looks.get(n)).cloned().unwrap_or_default(),
        order: number(&tag, "priority").unwrap_or(0),
        stop: flag(&tag, "stopIfTrue", false),
    }))
}

fn when(tag: &Tag, inside: &Inside, place: &Place) -> Option<When> {
    let text = |compare| Some(When::Text(compare, Arc::from(tag.attr("", "text")?)));
    let first = || inside.formulas.first().map(|text| place.formula(text));
    Some(match tag.attr("", "type")? {
        "cellIs" => {
            let relation = relation(tag.attr("", "operator")?)?;
            When::Is(relation, formulas(&inside.formulas, relation, place)?)
        }
        "containsText" => text(Compare::Contains)?,
        "notContainsText" => text(Compare::Lacks)?,
        "beginsWith" => text(Compare::Begins)?,
        "endsWith" => text(Compare::Ends)?,
        "top10" => When::Top { count: number(tag, "rank")?, largest: !flag(tag, "bottom", false), percent: flag(tag, "percent", false) },
        "aboveAverage" if tag.attr("", "stdDev").is_none() && !flag(tag, "equalAverage", false) => When::Average { above: flag(tag, "aboveAverage", true) },
        "duplicateValues" => When::Twice,
        "uniqueValues" => When::Once,
        "colorScale" if inside.stops.len() == inside.colours.len() && inside.stops.len() >= 2 => {
            let stops = inside.stops.iter().zip(&inside.colours).map(|(stop_, colour)| Some((stop(stop_, place)?, (*colour)?)));
            When::Scale(stops.collect::<Option<_>>()?)
        }
        "dataBar" => match (&inside.stops[..], &inside.colours[..]) {
            ([low, high], [Some(colour)]) => When::Bar { low: stop(low, place)?, high: stop(high, place)?, colour: *colour },
            _ => return None,
        },
        // Dates of last week, empty cells and the like carry a formula that says the same.
        "expression" | "timePeriod" | "containsBlanks" | "notContainsBlanks" | "containsErrors" | "notContainsErrors" => When::Formula(first()?),
        _ => return None,
    })
}

fn stop((kind, value): &(String, String), place: &Place) -> Option<Stop> {
    let number = || value.trim().parse::<f64>().ok().filter(|n| n.is_finite());
    Some(match kind.as_str() {
        "min" | "autoMin" => Stop::Lowest,
        "max" | "autoMax" => Stop::Highest,
        "num" => number().map(Stop::Number).unwrap_or_else(|| Stop::Formula(place.formula(value))),
        "percent" => Stop::Percent(number()?),
        "percentile" => Stop::Percentile(number()?),
        "formula" => Stop::Formula(place.formula(value)),
        _ => return None,
    })
}

fn relation(operator: &str) -> Option<Relation> {
    Some(match operator {
        "equal" => Relation::Equal,
        "notEqual" => Relation::Not,
        "lessThan" => Relation::Less,
        "lessThanOrEqual" => Relation::LessEqual,
        "greaterThan" => Relation::Greater,
        "greaterThanOrEqual" => Relation::GreaterEqual,
        "between" => Relation::Between,
        "notBetween" => Relation::Outside,
        _ => return None,
    })
}

/// One formula, or two for a range of values.
fn formulas(texts: &[String], relation: Relation, place: &Place) -> Option<Vec<Formula>> {
    let count = if matches!(relation, Relation::Between | Relation::Outside) { 2 } else { 1 };
    Some(texts.get(..count)?.iter().map(|text| place.formula(text)).collect())
}

/// Reads one `dataValidation`. `None`: it allows everything and has nothing to say.
pub fn validation(xml: &str, place: &Place) -> Result<Option<Validation>, Error> {
    let mut reader = Reader::new(xml, NAMES);
    let Event::Start(tag) = reader.next()? else { return Err(Error::Damaged) };
    let mut texts = Vec::new();
    while let Some(event) = reader.more()? {
        if matches!(&event, Event::Start(tag) if matches!(tag.key(), ("x", "formula1" | "formula2"))) {
            texts.push(reader.text()?);
        }
    }
    let relation = relation(tag.attr("", "operator").unwrap_or("between"));
    let compare = |make: fn(Relation, Vec<Formula>) -> Allow| {
        let relation = relation?;
        Some(make(relation, formulas(&texts, relation, place)?))
    };
    let allow = match tag.attr("", "type").unwrap_or("none") {
        "whole" => compare(Allow::Whole),
        "decimal" => compare(Allow::Decimal),
        "date" => compare(Allow::Date),
        "time" => compare(Allow::Time),
        "textLength" => compare(Allow::Length),
        "custom" => texts.first().map(|text| Allow::Formula(place.formula(text))),
        "list" => texts.first().map(|text| match text.trim().strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
            Some(list) => Allow::List(list.replace("\"\"", "\"").split(',').map(|entry| Arc::from(entry.trim())).collect()),
            None => Allow::ListFrom(place.formula(text)),
        }),
        _ => None,
    };
    let message = |show: &str, title: &str, text: &str| {
        let pair = (String::from(tag.attr("", title).unwrap_or("")), String::from(tag.attr("", text).unwrap_or("")));
        (flag(&tag, show, false) && !(pair.0.is_empty() && pair.1.is_empty())).then_some(pair)
    };
    Ok(allow.map(|allow| Validation {
        areas: areas(tag.attr("", "sqref").unwrap_or("")),
        allow,
        empty_too: flag(&tag, "allowBlank", false),
        strict: flag(&tag, "showErrorMessage", false) && tag.attr("", "errorStyle").is_none_or(|style| style == "stop"),
        hint: message("showInputMessage", "promptTitle", "prompt"),
        refusal: message("showErrorMessage", "errorTitle", "error"),
    }))
}

impl Place<'_> {
    /// A formula of this sheet that is no cell.
    pub fn formula(&self, text: &str) -> Formula {
        formula::read_or_keep(self.book, self.sheet, text.trim(), Grammar::XLSX)
    }
}
