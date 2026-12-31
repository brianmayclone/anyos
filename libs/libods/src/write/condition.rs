//! Conditional formats and rules for what may be typed.
use super::{address, inner, number, styles::colour, text::paragraphs};
use alloc::{format, string::{String, ToString}, vec::Vec};
use libopc::xml::Writer;
use libsheet::{sheet::{Allow, Compare, Look, Relation, Rule, Stop, Validation, When}, Area, Formula, Sheet, Workbook};

fn sign(relation: Relation) -> &'static str {
    match relation {
        Relation::Equal => "=",
        Relation::Not => "!=",
        Relation::Less => "<",
        Relation::LessEqual => "<=",
        Relation::Greater => ">",
        Relation::GreaterEqual | Relation::Between | Relation::Outside => ">=",
    }
}

fn overlap(one: &Rule, other: &Rule) -> bool {
    let meet = |a: &Area, b: &Area| a.first.row <= b.last.row && b.first.row <= a.last.row && a.first.column <= b.last.column && b.first.column <= a.last.column;
    one.areas.len() * other.areas.len() > 10_000 || one.areas.iter().any(|a| other.areas.iter().any(|b| meet(a, b)))
}

/// Writes all rules of a sheet. `false`: one of them could not be written.
pub fn rules(out: &mut Writer, sheet: &Sheet, looks: &mut Vec<Look>, book: &Workbook) -> bool {
    let mut sorted: Vec<&Rule> = sheet.rules.iter().filter(|rule| !rule.areas.is_empty()).collect();
    sorted.sort_by_key(|rule| rule.order);
    if sorted.is_empty() {
        return true;
    }
    let mut good = true;
    out.start("calcext:conditional-formats");
    let mut at = 0;
    while at < sorted.len() {
        // In one format only the first condition that is met counts. That is what "stop" means.
        let first = sorted[at];
        let mut end = at + 1;
        while end < sorted.len() && sorted[end - 1].stop && sorted[end].areas == first.areas {
            end += 1;
        }
        let last = sorted[end - 1];
        good &= !(last.stop && sorted[end..].iter().take(1000).any(|later| overlap(last, later)));
        out.start("calcext:conditional-format");
        let areas: Vec<String> = first.areas.iter().map(|area| address(book, sheet.id(), *area, false)).collect();
        out.attr("calcext:target-range-address", &areas.join(" "));
        let base = address(book, sheet.id(), Area::cell(first.areas[0].first), false);
        for rule in &sorted[at..end] {
            good &= self::rule(out, rule, &base, looks, book).is_some();
        }
        out.end();
        at = end;
    }
    out.end();
    good
}

fn rule(out: &mut Writer, rule: &Rule, base: &str, looks: &mut Vec<Look>, book: &Workbook) -> Option<()> {
    let value = match &rule.when {
        When::Is(relation, formulas) => {
            let first = inner(formulas.first()?, book)?;
            match relation {
                Relation::Between => format!("between({first},{})", inner(formulas.get(1)?, book)?),
                Relation::Outside => format!("not-between({first},{})", inner(formulas.get(1)?, book)?),
                _ => format!("{}{first}", sign(*relation)),
            }
        }
        When::Formula(formula) => format!("formula-is({})", inner(formula, book)?),
        When::Text(compare, text) => {
            let name = match compare {
                Compare::Begins => "begins-with",
                Compare::Ends => "ends-with",
                Compare::Lacks => "not-contains-text",
                _ => "contains-text",
            };
            format!("{name}(\"{}\")", text.replace('"', "\"\""))
        }
        When::Top { count, largest, percent } => {
            format!("{}-{}({count})", if *largest { "top" } else { "bottom" }, if *percent { "percent" } else { "elements" })
        }
        When::Average { above } => String::from(if *above { "above-average" } else { "below-average" }),
        When::Twice => "duplicate".into(),
        When::Once => "unique".into(),
        When::Scale(stops) => {
            let entries = stops.iter().map(|(one, own)| Some((stop(one, book)?, own))).collect::<Option<Vec<_>>>()?;
            out.start("calcext:color-scale");
            for ((kind, value), own) in entries {
                out.empty("calcext:color-scale-entry", &[("calcext:value", &value), ("calcext:type", kind), ("calcext:color", &colour(own.rgb))]);
            }
            out.end();
            return Some(());
        }
        When::Bar { low, high, colour: own } => {
            let ends = [stop(low, book)?, stop(high, book)?];
            out.start("calcext:data-bar");
            out.attr("calcext:positive-color", &colour(own.rgb));
            out.attr("calcext:axis-position", "none");
            for (kind, value) in ends {
                out.empty("calcext:formatting-entry", &[("calcext:value", &value), ("calcext:type", kind)]);
            }
            out.end();
            return Some(());
        }
    };
    let look = looks.iter().position(|look| *look == rule.look).unwrap_or_else(|| {
        looks.push(rule.look.clone());
        looks.len() - 1
    });
    out.empty("calcext:condition", &[("calcext:apply-style-name", &format!("Condition{look}")), ("calcext:value", &value), ("calcext:base-cell-address", base)]);
    Some(())
}

fn stop(stop: &Stop, book: &Workbook) -> Option<(&'static str, String)> {
    Some(match stop {
        Stop::Lowest => ("minimum", "0".into()),
        Stop::Highest => ("maximum", "0".into()),
        Stop::Number(n) => ("number", number(*n)),
        Stop::Percent(n) => ("percent", number(*n)),
        Stop::Percentile(n) => ("percentile", number(*n)),
        Stop::Formula(formula) => ("formula", inner(formula, book)?),
    })
}

/// The condition of a validation. `None` if a formula has no counterpart.
fn condition(allow: &Allow, book: &Workbook) -> Option<String> {
    let compare = |value: &str, relation: Relation, formulas: &[Formula]| -> Option<String> {
        let first = inner(formulas.first()?, book)?;
        Some(match relation {
            Relation::Between => format!("{value}-is-between({first},{})", inner(formulas.get(1)?, book)?),
            Relation::Outside => format!("{value}-is-not-between({first},{})", inner(formulas.get(1)?, book)?),
            _ => format!("{value}(){}{first}", sign(relation)),
        })
    };
    let kind = |kind: &str, relation: &Relation, formulas: &[Formula]| Some(format!("cell-content-is-{kind}() and {}", compare("cell-content", *relation, formulas)?));
    match allow {
        Allow::List(list) => {
            let list: Vec<String> = list.iter().map(|text| format!("\"{}\"", text.replace('"', "\"\""))).collect();
            Some(format!("cell-content-is-in-list({})", list.join(";")))
        }
        Allow::ListFrom(formula) => Some(format!("cell-content-is-in-list({})", inner(formula, book)?)),
        Allow::Whole(relation, formulas) => kind("whole-number", relation, formulas),
        Allow::Decimal(relation, formulas) => kind("decimal-number", relation, formulas),
        Allow::Date(relation, formulas) => kind("date", relation, formulas),
        Allow::Time(relation, formulas) => kind("time", relation, formulas),
        Allow::Length(relation, formulas) => compare("cell-content-text-length", *relation, formulas),
        Allow::Formula(formula) => Some(format!("is-true-formula({})", inner(formula, book)?)),
    }
}

/// Writes one validation. `false` if it cannot be written.
pub fn validation(out: &mut Writer, name: &str, one: &Validation, sheet: &Sheet, book: &Workbook) -> bool {
    let (Some(condition), Some(area)) = (condition(&one.allow, book), one.areas.first()) else { return false };
    let yes = |on: bool| if on { "true" } else { "false" };
    out.start("table:content-validation");
    out.attr("table:name", name);
    out.attr("table:condition", &format!("of:{condition}"));
    out.attr("table:allow-empty-cell", yes(one.empty_too));
    out.attr("table:base-cell-address", &address(book, sheet.id(), Area::cell(area.first), false));
    if let Some(hint) = &one.hint {
        message(out, "table:help-message", hint, &[("table:display", "true")]);
    }
    let shown = yes(one.strict || one.refusal.is_some()).to_string();
    let kind = if one.strict { "stop" } else { "warning" };
    message(out, "table:error-message", one.refusal.as_ref().unwrap_or(&Default::default()), &[("table:message-type", kind), ("table:display", &shown)]);
    out.end();
    true
}

fn message(out: &mut Writer, name: &str, (title, text): &(String, String), attrs: &[(&str, &str)]) {
    out.start(name);
    if !title.is_empty() {
        out.attr("table:title", title);
    }
    attrs.iter().for_each(|(name, value)| out.attr(name, value));
    if !text.is_empty() {
        paragraphs(out, text, &[], None);
    }
    out.end();
}
