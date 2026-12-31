//! Conditional formats and rules for what may be typed.
use super::{number, strings::flag, styles::{colour, Looks}};
use alloc::{format, string::{String, ToString}, vec::Vec};
use libopc::xml::Writer;
use libsheet::{sheet::{Allow, Compare, Relation, Rule, Stop, Validation, When}, Area, Formula, Grammar, Workbook};

pub fn sqref(areas: &[Area]) -> String {
    areas.iter().map(Area::to_string).collect::<Vec<_>>().join(" ")
}

fn relation(relation: Relation) -> &'static str {
    match relation {
        Relation::Equal => "equal",
        Relation::Not => "notEqual",
        Relation::Less => "lessThan",
        Relation::LessEqual => "lessThanOrEqual",
        Relation::Greater => "greaterThan",
        Relation::GreaterEqual => "greaterThanOrEqual",
        Relation::Between => "between",
        Relation::Outside => "notBetween",
    }
}

fn formula(out: &mut Writer, name: &str, text: &str) {
    out.start(name);
    out.text(text);
    out.end();
}

pub fn rule(out: &mut Writer, rule: &Rule, looks: &mut Looks, book: &Workbook) {
    let Some(first) = rule.areas.first() else { return };
    out.start("conditionalFormatting");
    out.attr("sqref", &sqref(&rule.areas));
    out.start("cfRule");
    let attr = |out: &mut Writer, kind: &str| out.attr("type", kind);
    attr(out, match &rule.when {
        When::Is(..) => "cellIs",
        When::Formula(_) => "expression",
        When::Text(compare, _) => text_kind(*compare).0,
        When::Top { .. } => "top10",
        When::Average { .. } => "aboveAverage",
        When::Twice => "duplicateValues",
        When::Once => "uniqueValues",
        When::Scale(_) => "colorScale",
        When::Bar { .. } => "dataBar",
    });
    if let Some(look) = looks.number(&rule.look) {
        out.attr("dxfId", &look.to_string());
    }
    out.attr("priority", &rule.order.max(1).to_string());
    flag(out, "stopIfTrue", rule.stop, false);
    let text = |f: &Formula| f.text(book, Grammar::XLSX);
    match &rule.when {
        When::Is(kind, formulas) => {
            out.attr("operator", relation(*kind));
            formulas.iter().for_each(|f| formula(out, "formula", &text(f)));
        }
        When::Formula(own) => formula(out, "formula", &text(own)),
        When::Text(compare, needle) => {
            let quoted = format!("\"{}\"", needle.replace('"', "\"\""));
            let cell = first.first;
            out.attr("operator", text_kind(*compare).1);
            out.attr("text", needle);
            formula(out, "formula", &match compare {
                Compare::Lacks => format!("ISERROR(SEARCH({quoted},{cell}))"),
                Compare::Begins => format!("LEFT({cell},LEN({quoted}))={quoted}"),
                Compare::Ends => format!("RIGHT({cell},LEN({quoted}))={quoted}"),
                _ => format!("NOT(ISERROR(SEARCH({quoted},{cell})))"),
            });
        }
        When::Top { count, largest, percent } => {
            flag(out, "percent", *percent, false);
            flag(out, "bottom", !largest, false);
            out.attr("rank", &count.to_string());
        }
        When::Average { above } => flag(out, "aboveAverage", *above, true),
        When::Twice | When::Once => {}
        When::Scale(stops) => {
            out.start("colorScale");
            stops.iter().for_each(|(one, _)| stop(out, one, book));
            stops.iter().for_each(|(_, own)| colour(out, "color", own));
            out.end();
        }
        When::Bar { low, high, colour: own } => {
            out.start("dataBar");
            stop(out, low, book);
            stop(out, high, book);
            colour(out, "color", own);
            out.end();
        }
    }
    out.end();
    out.end();
}

/// Type and operator.
fn text_kind(compare: Compare) -> (&'static str, &'static str) {
    match compare {
        Compare::Lacks => ("notContainsText", "notContains"),
        Compare::Begins => ("beginsWith", "beginsWith"),
        Compare::Ends => ("endsWith", "endsWith"),
        _ => ("containsText", "containsText"),
    }
}

fn stop(out: &mut Writer, stop: &Stop, book: &Workbook) {
    let (kind, value) = match stop {
        Stop::Lowest => ("min", None),
        Stop::Highest => ("max", None),
        Stop::Number(n) => ("num", Some(number(*n))),
        Stop::Percent(n) => ("percent", Some(number(*n))),
        Stop::Percentile(n) => ("percentile", Some(number(*n))),
        Stop::Formula(f) => ("formula", Some(f.text(book, Grammar::XLSX))),
    };
    out.start("cfvo");
    out.attr("type", kind);
    if let Some(value) = value {
        out.attr("val", &value);
    }
    out.end();
}

/// Excel has no room for more than 255 letters in a list, and a comma always ends an entry.
pub fn list_fits(validation: &Validation) -> bool {
    match &validation.allow {
        Allow::List(list) => !list.iter().any(|e| e.contains(',')) && list.iter().map(|e| e.encode_utf16().count() + 1).sum::<usize>() <= 256,
        _ => true,
    }
}

pub fn validations(out: &mut Writer, all: &[Validation], book: &Workbook) {
    let all: Vec<_> = all.iter().filter(|v| list_fits(v) && !v.areas.is_empty()).collect();
    if all.is_empty() {
        return;
    }
    out.start("dataValidations");
    out.attr("count", &all.len().to_string());
    for one in all {
        let text = |f: &Formula| f.text(book, Grammar::XLSX);
        let many = |formulas: &Vec<Formula>| formulas.iter().map(text).collect::<Vec<_>>();
        let (kind, operator, formulas) = match &one.allow {
            Allow::List(list) => ("list", None, Vec::from([format!("\"{}\"", list.iter().map(|e| e.replace('"', "\"\"")).collect::<Vec<_>>().join(","))])),
            Allow::ListFrom(f) => ("list", None, Vec::from([text(f)])),
            Allow::Whole(r, f) => ("whole", Some(*r), many(f)),
            Allow::Decimal(r, f) => ("decimal", Some(*r), many(f)),
            Allow::Date(r, f) => ("date", Some(*r), many(f)),
            Allow::Time(r, f) => ("time", Some(*r), many(f)),
            Allow::Length(r, f) => ("textLength", Some(*r), many(f)),
            Allow::Formula(f) => ("custom", None, Vec::from([text(f)])),
        };
        out.start("dataValidation");
        out.attr("type", kind);
        if !one.strict && one.refusal.is_some() {
            out.attr("errorStyle", "warning");
        }
        if let Some(r) = operator.filter(|r| *r != Relation::Between) {
            out.attr("operator", relation(r));
        }
        flag(out, "allowBlank", one.empty_too, false);
        flag(out, "showInputMessage", one.hint.is_some(), false);
        flag(out, "showErrorMessage", one.strict || one.refusal.is_some(), false);
        for (message, names) in [(&one.refusal, ["errorTitle", "error"]), (&one.hint, ["promptTitle", "prompt"])] {
            if let Some((title, text)) = message {
                for (name, value) in names.into_iter().zip([title, text]).filter(|(_, value)| !value.is_empty()) {
                    out.attr(name, value);
                }
            }
        }
        out.attr("sqref", &sqref(&one.areas));
        for (place, text) in formulas.iter().enumerate() {
            formula(out, if place == 0 { "formula1" } else { "formula2" }, text);
        }
        out.end();
    }
    out.end();
}
