//! COUNTIF, SUMIFS and the others that only look at some cells, and the functions for
//! tables with a row of titles.
use super::{math::Sum, num, of};
use crate::{calc::{Answer, Arg, Criterion, Fail, Machine}, place::{Area, At}, sheet::SheetId, value::{Error, Value}};
use alloc::vec::Vec;

type Place = (SheetId, Area);

/// Finds the cells that meet all conditions, as distances from the first cell, and how many
/// empty ones behind the used part of the sheet meet them too.
fn meeting(m: &mut Machine, conditions: &[(Place, Criterion)], visit: &mut dyn FnMut(&mut Machine, u32, u32) -> Answer<()>) -> Answer<u64> {
    let (rows, columns) = (conditions[0].0 .1.rows(), conditions[0].0 .1.columns());
    if conditions.iter().any(|((_, a), _)| (a.rows(), a.columns()) != (rows, columns)) {
        return Err(Error::Value.into());
    }
    for ((id, area), _) in conditions {
        m.need(*id, *area)?;
    }
    // A condition that no empty cell meets needs a look at few cells only
    let first = conditions.iter().position(|(_, c)| !c.fits(m, &Value::Empty));
    if let Some(first) = first {
        let ((id, area), criterion) = &conditions[first];
        let sheet = m.sheet(*id)?;
        for (at, cell) in sheet.cells(*area) {
            if !criterion.fits(m, &cell.value) {
                continue;
            }
            let (row, column) = (at.row - area.first.row, at.column - area.first.column);
            if meets(m, conditions, first, row, column)? {
                visit(m, row, column)?;
            }
        }
        return Ok(0);
    }
    // The rest of a whole column is empty
    let mut kept = 1;
    for ((id, area), _) in conditions {
        kept = kept.max(m.filled(*id, *area)?.rows());
    }
    for row in 0..kept {
        for column in 0..columns {
            if meets(m, conditions, usize::MAX, row, column)? {
                visit(m, row, column)?;
            }
        }
    }
    Ok((rows - kept) as u64 * columns as u64)
}

fn meets(m: &Machine, conditions: &[(Place, Criterion)], except: usize, row: u32, column: u32) -> Answer<bool> {
    for (at, ((id, area), criterion)) in conditions.iter().enumerate() {
        if at != except && !criterion.fits(m, m.sheet(*id)?.value(At::new(area.first.row + row, area.first.column + column))) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Runs once for each value of a condition that is an array: SUM(COUNTIF(A1:A9,{"a","b"})).
fn with_conditions(m: &mut Machine, args: &[Arg], one: &mut dyn FnMut(&mut Machine, &[(Place, Criterion)]) -> Answer) -> Answer<Arg> {
    if args.len() % 2 != 0 {
        return Err(Error::Value.into());
    }
    let areas = args.chunks(2).map(|pair| m.reference(&pair[0])).collect::<Answer<Vec<_>>>()?;
    let wanted: Vec<Arg> = args.chunks(2).map(|pair| pair[1].clone()).collect();
    m.each(&wanted, &mut |m, v| {
        let conditions: Vec<(Place, Criterion)> = areas.iter().zip(v).map(|(area, value)| (*area, Criterion::new(m, value))).collect();
        one(m, &conditions)
    })
}

pub(super) fn countifs(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    with_conditions(m, args, &mut |m, conditions| {
        let mut count = 0u64;
        let others = meeting(m, conditions, &mut |_, _, _| {
            count += 1;
            Ok(())
        })?;
        num((count + others) as f64)
    })
}

/// Visits the numbers of `values` beside the cells that meet the conditions.
fn numbers(m: &mut Machine, values: Place, conditions: &[(Place, Criterion)], visit: &mut dyn FnMut(f64)) -> Answer<()> {
    let area = &conditions[0].0 .1;
    let shape = Area { first: values.1.first, last: At::new((values.1.first.row + area.rows() - 1).min(crate::place::ROWS - 1), (values.1.first.column + area.columns() - 1).min(crate::place::COLUMNS - 1)) };
    m.need(values.0, shape)?;
    meeting(m, conditions, &mut |m, row, column| {
        match m.sheet(values.0)?.value(At::new(shape.first.row + row, shape.first.column + column)) {
            Value::Number(n) => visit(*n),
            Value::Error(error) => return Err(Fail::Error(*error)),
            _ => {}
        }
        Ok(())
    })?;
    Ok(())
}

/// `args`: the values, then pairs of areas and conditions.
fn with_values(m: &mut Machine, values: &Arg, args: &[Arg], strict: bool, result: fn(&[f64]) -> Answer) -> Answer<Arg> {
    let values = m.reference(values)?;
    let first = m.reference(&args[0])?.1;
    if strict && (values.1.rows(), values.1.columns()) != (first.rows(), first.columns()) {
        return Err(Error::Value.into());
    }
    with_conditions(m, args, &mut |m, conditions| {
        let mut list = Vec::new();
        numbers(m, values, conditions, &mut |n| list.push(n))?;
        result(&list)
    })
}

fn sum_of(list: &[f64]) -> Answer {
    num(Sum::of(list.iter().copied()))
}
fn mean_of(list: &[f64]) -> Answer {
    num(super::stats::mean(list)?)
}

/// SUMIF has its values at the end, and may leave them out.
fn values_last(args: &[Arg]) -> &Arg {
    match args.get(2) {
        Some(Arg::Missing) | None => &args[0],
        Some(arg) => arg,
    }
}

pub(super) fn sumif(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    with_values(m, values_last(args), &args[..2], false, sum_of)
}
pub(super) fn averageif(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    with_values(m, values_last(args), &args[..2], false, mean_of)
}
pub(super) fn sumifs(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    with_values(m, &args[0], &args[1..], true, sum_of)
}
pub(super) fn averageifs(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    with_values(m, &args[0], &args[1..], true, mean_of)
}
pub(super) fn maxifs(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    with_values(m, &args[0], &args[1..], true, |l| num(l.iter().copied().reduce(f64::max).unwrap_or(0.0)))
}
pub(super) fn minifs(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    with_values(m, &args[0], &args[1..], true, |l| num(l.iter().copied().reduce(f64::min).unwrap_or(0.0)))
}

/// The values of one column of a table, from the rows that meet the conditions. Each
/// row of conditions is another way to be chosen, inside a row all must be met.
fn records(m: &mut Machine, args: &[Arg]) -> Answer<Vec<Value>> {
    let (table_id, table) = m.reference(&args[0])?;
    let (rules_id, rules) = m.reference(&args[2])?;
    let (sheet, rule_sheet) = (m.need(table_id, table)?, m.need(rules_id, rules)?);
    let title = |m: &Machine, text: &Value| -> Option<u32> {
        let wanted = m.text(text).ok()?;
        (table.first.column..=table.last.column).find(|c| m.text(sheet.value(At::new(table.first.row, *c))).is_ok_and(|t| crate::collate::same(t.trim(), wanted.trim())))
    };
    let field = match &args[1] {
        Arg::Missing => None,
        arg => Some(match m.value(arg)? {
            Value::Number(n) if n >= 1.0 && n <= table.columns() as f64 => table.first.column + n as u32 - 1,
            Value::Number(_) => return Err(Error::Value.into()),
            value => title(m, &value).ok_or(Error::Value)?,
        }),
    };
    let mut ways = Vec::new();
    for row in rules.first.row + 1..=rules.last.row {
        let mut way = Vec::new();
        for column in rules.first.column..=rules.last.column {
            let value = rule_sheet.value(At::new(row, column));
            if value.is_empty() {
                continue;
            }
            let target = title(m, rule_sheet.value(At::new(rules.first.row, column))).ok_or(Error::Value)?;
            // A text alone also finds longer ones that begin with it
            let value = match value {
                Value::Text(t) if !t.starts_with(['=', '<', '>']) && m.number(value).is_err() => Value::text(&alloc::format!("{t}*")),
                other => other.clone(),
            };
            way.push((target, Criterion::new(m, &value)));
        }
        ways.push(way);
    }
    let last = m.filled(table_id, table)?.last.row;
    let mut found = Vec::new();
    for row in table.first.row + 1..=last {
        if ways.iter().any(|way| way.iter().all(|(column, c)| c.fits(m, sheet.value(At::new(row, *column))))) {
            // Without a field each row counts
            found.push(field.map_or(Value::Bool(true), |column| sheet.value(At::new(row, column)).clone()));
        }
    }
    Ok(found)
}

pub(super) fn database(m: &mut Machine, args: &[Arg], result: fn(&[f64]) -> Answer) -> Answer<Arg> {
    let mut list = Vec::new();
    for value in records(m, args)? {
        match value {
            Value::Number(n) => list.push(n),
            Value::Error(error) => return Err(error.into()),
            _ => {}
        }
    }
    of(result(&list))
}

pub(super) fn dsum(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    database(m, args, sum_of)
}
pub(super) fn daverage(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    database(m, args, mean_of)
}
pub(super) fn dcount(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    if matches!(args[1], Arg::Missing) {
        return dcounta(m, args);
    }
    of(num(records(m, args)?.iter().filter(|v| matches!(v, Value::Number(_))).count() as f64))
}
pub(super) fn dcounta(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    of(num(records(m, args)?.iter().filter(|v| !v.is_empty()).count() as f64))
}
pub(super) fn dget(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    match records(m, args)?.as_slice() {
        [] => Err(Error::Value.into()),
        [value] => Ok(Arg::One(value.clone())),
        _ => Err(Error::Num.into()),
    }
}
