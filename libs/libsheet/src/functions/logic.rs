//! Decisions, and questions about values.
use super::{num, of};
use crate::{calc::{compare, Answer, Arg, Fail, Machine}, formula::Expr, value::{Error, Value}};

pub(super) fn yes(value: bool) -> Answer {
    Ok(Value::Bool(value))
}

/// AND, OR and XOR. Texts in cells do not count.
fn truths(m: &mut Machine, args: &[Arg]) -> Answer<(u64, u64)> {
    let (mut on, mut off) = (0, 0);
    for arg in args {
        // "TRUE" as a text in the formula counts
        if let Arg::One(Value::Text(text)) = arg {
            let truth = m.truth(&Value::Text(text.clone()))?;
            (on, off) = (on + truth as u64, off + !truth as u64);
            continue;
        }
        m.visit(core::slice::from_ref(arg), &mut |value, direct, times| {
            match value {
                Value::Bool(true) => on += times,
                Value::Bool(false) => off += times,
                Value::Number(n) if *n != 0.0 => on += times,
                Value::Number(_) => off += times,
                Value::Empty if direct => off += 1,
                Value::Error(error) => return Err((*error).into()),
                _ => {}
            }
            Ok(())
        })?;
    }
    if on + off == 0 { Err(Error::Value.into()) } else { Ok((on, off)) }
}

pub(super) fn and(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    of(yes(truths(m, args)?.1 == 0))
}
pub(super) fn or(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    of(yes(truths(m, args)?.0 > 0))
}
pub(super) fn xor(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    of(yes(truths(m, args)?.0 % 2 == 1))
}

fn is_many(m: &Machine, arg: &Arg) -> bool {
    match arg {
        Arg::Many(array) => array.rows > 1 || array.columns > 1,
        Arg::Area(_, area) => m.array && area.first != area.last,
        _ => false,
    }
}

/// A branch that was left out is 0.
fn branch(m: &mut Machine, tree: Option<&Expr>, other: Value) -> Answer<Arg> {
    match tree {
        None => Ok(Arg::One(other)),
        Some(Expr::Missing) => Ok(Arg::One(Value::Number(0.0))),
        Some(tree) => m.evaluate(tree),
    }
}

/// An error becomes a value, so that other elements of an array still count.
fn soft(result: Answer<Arg>) -> Answer<Arg> {
    match result {
        Err(Fail::Error(error)) => Ok(Arg::One(Value::Error(error))),
        other => other,
    }
}

pub(super) fn if_(m: &mut Machine, args: &[Expr]) -> Answer<Arg> {
    let condition = m.evaluate(&args[0])?;
    if is_many(m, &condition) {
        let then = soft(branch(m, args.get(1), Value::Bool(true)))?;
        let other = soft(branch(m, args.get(2), Value::Bool(false)))?;
        return m.each(&[condition, then, other], &mut |m, v| Ok(if m.truth(&v[0])? { v[1].clone() } else { v[2].clone() }));
    }
    // Only one of the two is calculated
    let value = m.value(&condition)?;
    if m.truth(&value)? { branch(m, args.get(1), Value::Bool(true)) } else { branch(m, args.get(2), Value::Bool(false)) }
}

pub(super) fn ifs(m: &mut Machine, args: &[Expr]) -> Answer<Arg> {
    if args.len() % 2 != 0 {
        return Err(Error::NotAvailable.into());
    }
    for pair in args.chunks(2) {
        let condition = m.evaluate(&pair[0])?;
        let value = m.value(&condition)?;
        if m.truth(&value)? {
            return branch(m, pair.get(1), Value::Bool(true));
        }
    }
    Err(Error::NotAvailable.into())
}

pub(super) fn switch(m: &mut Machine, args: &[Expr]) -> Answer<Arg> {
    let wanted = m.evaluate(&args[0])?;
    let wanted = m.value(&wanted)?;
    if let Value::Error(error) = wanted {
        return Err(error.into());
    }
    for pair in args[1..].chunks(2) {
        let [case, result] = pair else { return branch(m, pair.first(), Value::Empty) };
        let case = m.evaluate(case)?;
        let case = m.value(&case)?;
        if core::mem::discriminant(&case) == core::mem::discriminant(&wanted) && compare(&case, &wanted).is_eq() {
            return branch(m, Some(result), Value::Empty);
        }
    }
    Err(Error::NotAvailable.into())
}

fn unless(m: &mut Machine, args: &[Expr], caught: fn(Error) -> bool) -> Answer<Arg> {
    let first = soft(m.evaluate(&args[0]))?;
    if is_many(m, &first) {
        let other = soft(branch(m, args.get(1), Value::Empty))?;
        return m.each(&[first, other], &mut |_, v| Ok(if matches!(v[0], Value::Error(e) if caught(e)) { v[1].clone() } else { v[0].clone() }));
    }
    let value = match m.value(&first) {
        Err(Fail::Error(error)) => Value::Error(error),
        other => other?,
    };
    match value {
        Value::Error(error) if caught(error) => branch(m, args.get(1), Value::Empty),
        value => Ok(Arg::One(value)),
    }
}

pub(super) fn iferror(m: &mut Machine, args: &[Expr]) -> Answer<Arg> {
    unless(m, args, |_| true)
}
pub(super) fn ifna(m: &mut Machine, args: &[Expr]) -> Answer<Arg> {
    unless(m, args, |e| e == Error::NotAvailable)
}

pub(super) fn error_type(_: &mut Machine, v: &[Value]) -> Answer {
    match &v[0] {
        Value::Error(error) => num(match error {
            Error::Null => 1.0,
            Error::Div0 => 2.0,
            Error::Value => 3.0,
            Error::Ref | Error::Circle => 4.0,
            Error::Name => 5.0,
            Error::Num => 6.0,
            Error::NotAvailable => 7.0,
        }),
        _ => Err(Error::NotAvailable.into()),
    }
}

pub(super) fn type_(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    if is_many(m, &args[0]) {
        return of(num(64.0));
    }
    let value = match m.value(&args[0]) {
        Err(Fail::Error(error)) => Value::Error(error),
        other => other?,
    };
    of(num(match value {
        Value::Number(_) | Value::Empty => 1.0,
        Value::Text(_) => 2.0,
        Value::Bool(_) => 4.0,
        Value::Error(_) => 16.0,
    }))
}

pub(super) fn is_formula(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (id, area) = m.reference(&args[0])?;
    let sheet = m.sheet(id)?;
    of(yes(sheet.cell(area.first).is_some_and(|c| c.formula.is_some())))
}

pub(super) fn formula_text(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (id, area) = m.reference(&args[0])?;
    let formula = m.sheet(id)?.cell(area.first).and_then(|c| c.formula.as_ref()).ok_or(Error::NotAvailable)?;
    let text = formula.text(m.book, crate::Grammar::of_language(m.book.locale.language));
    Ok(Arg::One(Value::text(&if formula.array.is_some() { alloc::format!("{{={text}}}") } else { alloc::format!("={text}") })))
}
