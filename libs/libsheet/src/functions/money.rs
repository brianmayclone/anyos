//! Interest, loans and depreciation. Money that is paid is negative, money that comes in positive.
use super::{math::Sum, num, of};
use crate::{calc::{Answer, Arg, Machine}, value::{Error, Value}};
use alloc::vec::Vec;

fn numbers<const N: usize>(m: &Machine, v: &[Value]) -> Answer<[f64; N]> {
    let mut list = [0.0; N];
    for (at, value) in v.iter().take(N).enumerate() {
        list[at] = m.number(value)?;
    }
    Ok(list)
}

/// (1 + rate)^n, and what regular payments of 1 grow to.
fn growth(rate: f64, periods: f64, early: bool) -> (f64, f64) {
    if rate == 0.0 {
        return (1.0, periods);
    }
    let grown = libm::exp(periods * libm::log1p(rate));
    (grown, libm::expm1(periods * libm::log1p(rate)) / rate * if early { 1.0 + rate } else { 1.0 })
}

pub(super) fn future(rate: f64, periods: f64, payment: f64, present: f64, early: bool) -> f64 {
    let (grown, paid) = growth(rate, periods, early);
    -(present * grown + payment * paid)
}

fn payment(rate: f64, periods: f64, present: f64, future: f64, early: bool) -> Answer<f64> {
    let (grown, paid) = growth(rate, periods, early);
    if periods == 0.0 || paid == 0.0 { Err(Error::Num.into()) } else { Ok(-(present * grown + future) / paid) }
}

pub(super) fn pmt(m: &mut Machine, v: &[Value]) -> Answer {
    let [rate, periods, present, future, early] = numbers(m, v)?;
    num(payment(rate, periods, present, future, early != 0.0)?)
}

pub(super) fn fv(m: &mut Machine, v: &[Value]) -> Answer {
    let [rate, periods, payment, present, early] = numbers(m, v)?;
    num(future(rate, periods, payment, present, early != 0.0))
}

pub(super) fn pv(m: &mut Machine, v: &[Value]) -> Answer {
    let [rate, periods, payment, future, early] = numbers(m, v)?;
    let (grown, paid) = growth(rate, periods, early != 0.0);
    num(-(future + payment * paid) / grown)
}

pub(super) fn nper(m: &mut Machine, v: &[Value]) -> Answer {
    let [rate, payment, present, future, early] = numbers(m, v)?;
    if rate == 0.0 {
        return if payment == 0.0 { Err(Error::Num.into()) } else { num(-(present + future) / payment) };
    }
    let part = payment * if early != 0.0 { 1.0 + rate } else { 1.0 } / rate;
    let ratio = (part - future) / (present + part);
    if ratio <= 0.0 || rate <= -1.0 { Err(Error::Num.into()) } else { num(libm::log(ratio) / libm::log1p(rate)) }
}

/// The interest part of one payment.
fn interest(rate: f64, period: f64, periods: f64, present: f64, future_value: f64, early: bool) -> Answer<f64> {
    if period < 1.0 || period >= periods + 1.0 {
        return Err(Error::Num.into());
    }
    let payment = payment(rate, periods, present, future_value, early)?;
    if early && period == 1.0 {
        return Ok(0.0);
    }
    let left = future(rate, period - 1.0, payment, present, early);
    Ok(left * rate / if early { 1.0 + rate } else { 1.0 })
}

pub(super) fn ipmt(m: &mut Machine, v: &[Value]) -> Answer {
    let [rate, period, periods, present, future, early] = numbers(m, v)?;
    num(interest(rate, period, periods, present, future, early != 0.0)?)
}

pub(super) fn ppmt(m: &mut Machine, v: &[Value]) -> Answer {
    let [rate, period, periods, present, future, early] = numbers(m, v)?;
    num(payment(rate, periods, present, future, early != 0.0)? - interest(rate, period, periods, present, future, early != 0.0)?)
}

/// CUMIPMT and CUMPRINC
fn total(m: &mut Machine, v: &[Value], of_interest: bool) -> Answer {
    let [rate, periods, present, first, last, early] = numbers(m, v)?;
    let (first, last) = (libm::ceil(first), libm::trunc(last));
    if rate <= 0.0 || periods <= 0.0 || present <= 0.0 || first < 1.0 || last < first || last > periods || !matches!(early as i32, 0 | 1) || last > 100_000.0 {
        return Err(Error::Num.into());
    }
    let pay = payment(rate, periods, present, 0.0, early != 0.0)?;
    let mut sum = Sum::default();
    for period in first as u32..=last as u32 {
        let part = interest(rate, period as f64, periods, present, 0.0, early != 0.0)?;
        sum.add(if of_interest { part } else { pay - part }, 1);
    }
    num(sum.value())
}

pub(super) fn cumipmt(m: &mut Machine, v: &[Value]) -> Answer {
    total(m, v, true)
}
pub(super) fn cumprinc(m: &mut Machine, v: &[Value]) -> Answer {
    total(m, v, false)
}

pub(super) fn ispmt(m: &mut Machine, v: &[Value]) -> Answer {
    let [rate, period, periods, present] = numbers(m, v)?;
    if periods == 0.0 { Err(Error::Div0.into()) } else { num(present * rate * (period / periods - 1.0)) }
}

/// Finds where a function becomes 0: Newton with a numeric slope, and halving when it runs away.
fn root(function: &dyn Fn(f64) -> f64, guess: f64) -> Answer<f64> {
    let mut x = guess;
    for _ in 0..60 {
        let y = function(x);
        let step = libm::fabs(x).max(1e-4) * 1e-6;
        let slope = (function(x + step) - function(x - step)) / (2.0 * step);
        if !y.is_finite() || !slope.is_finite() || slope == 0.0 {
            break;
        }
        let next = x - y / slope;
        if next <= -1.0 {
            break;
        }
        if libm::fabs(next - x) < 1e-14 * libm::fabs(next).max(1e-3) {
            return Ok(next);
        }
        x = next;
    }
    // Look for a change of the sign, outwards from the guess
    let mut low = guess.max(-0.99);
    let mut found = None;
    let places = [-0.999_999, -0.99, -0.9, -0.7, -0.5, -0.3, -0.1, -0.01, 0.0, 0.01, 0.05, 0.1, 0.3, 0.5, 1.0, 2.0, 5.0, 10.0, 100.0, 1000.0];
    let mut best = f64::MAX;
    for pair in places.windows(2) {
        let (a, b) = (function(pair[0]), function(pair[1]));
        let distance = libm::fabs((pair[0] + pair[1]) / 2.0 - guess);
        if a.is_finite() && b.is_finite() && (a < 0.0) != (b < 0.0) && distance < best {
            best = distance;
            (low, found) = (pair[0], Some(pair[1]));
        }
    }
    let mut high = found.ok_or(Error::Num)?;
    let sign = function(low) < 0.0;
    for _ in 0..200 {
        let middle = (low + high) / 2.0;
        if (function(middle) < 0.0) == sign {
            low = middle;
        } else {
            high = middle;
        }
    }
    Ok((low + high) / 2.0)
}

/// Results that are only noise are 0.
fn quiet(x: f64) -> f64 {
    if libm::fabs(x) < 1e-13 { 0.0 } else { x }
}

pub(super) fn rate(m: &mut Machine, v: &[Value]) -> Answer {
    let [periods, payment, present, future_value, early, guess] = numbers(m, v)?;
    if periods <= 0.0 {
        return Err(Error::Num.into());
    }
    let guess = if v.len() > 5 { guess } else { 0.1 };
    num(quiet(root(&|rate| future_value - future(rate, periods, payment, present, early != 0.0), guess)?))
}

fn worth(rate: f64, list: &[f64]) -> f64 {
    let mut factor = 1.0;
    let mut sum = 0.0;
    for amount in list {
        sum += amount / factor;
        factor *= 1.0 + rate;
    }
    sum
}

fn single(m: &mut Machine, args: &[Arg], at: usize, other: f64) -> Answer<f64> {
    match args.get(at) {
        None | Some(Arg::Missing) => Ok(other),
        Some(arg) => m.value(arg).and_then(|v| m.number(&v)),
    }
}

pub(super) fn npv(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let rate = single(m, args, 0, 0.0)?;
    let list = m.list(&args[1..])?;
    if rate == -1.0 {
        return Err(Error::Div0.into());
    }
    of(num(worth(rate, &list) / (1.0 + rate)))
}

fn has_both_signs(list: &[f64]) -> bool {
    list.iter().any(|n| *n > 0.0) && list.iter().any(|n| *n < 0.0)
}

pub(super) fn irr(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let list = m.list(&args[..1])?;
    let guess = single(m, args, 1, 0.1)?;
    if !has_both_signs(&list) {
        return Err(Error::Num.into());
    }
    of(num(quiet(root(&|rate| worth(rate, &list), guess)?)))
}

pub(super) fn mirr(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let list = m.list(&args[..1])?;
    let (cost, gain) = (single(m, args, 1, 0.0)?, single(m, args, 2, 0.0)?);
    if !has_both_signs(&list) {
        return Err(Error::Div0.into());
    }
    let n = list.len() as f64;
    let paid: Vec<f64> = list.iter().map(|n| n.min(0.0)).collect();
    let got: Vec<f64> = list.iter().map(|n| n.max(0.0)).collect();
    let end = worth(gain, &got) * libm::pow(1.0 + gain, n - 1.0);
    of(num(libm::pow(end / -worth(cost, &paid), 1.0 / (n - 1.0)) - 1.0))
}

/// Amounts and days, for XNPV and XIRR.
fn dated(m: &mut Machine, amounts: &Arg, days: &Arg) -> Answer<Vec<(f64, f64)>> {
    let (amounts, days) = (m.list(core::slice::from_ref(amounts))?, m.list(core::slice::from_ref(days))?);
    if amounts.len() != days.len() || amounts.is_empty() || days.iter().any(|d| *d < days[0]) {
        return Err(Error::Num.into());
    }
    let first = libm::floor(days[0]);
    Ok(amounts.into_iter().zip(days.into_iter().map(|d| (libm::floor(d) - first) / 365.0)).collect())
}

fn dated_worth(rate: f64, list: &[(f64, f64)]) -> f64 {
    Sum::of(list.iter().map(|(amount, years)| amount / libm::pow(1.0 + rate, *years)))
}

pub(super) fn xnpv(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let rate = single(m, args, 0, 0.0)?;
    let list = dated(m, &args[1], &args[2])?;
    if rate <= -1.0 { Err(Error::Num.into()) } else { of(num(dated_worth(rate, &list))) }
}

pub(super) fn xirr(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let list = dated(m, &args[0], &args[1])?;
    let guess = single(m, args, 2, 0.1)?;
    if !has_both_signs(&list.iter().map(|p| p.0).collect::<Vec<_>>()) || guess <= -1.0 {
        return Err(Error::Num.into());
    }
    of(num(quiet(root(&|rate| dated_worth(rate, &list), guess)?)))
}

pub(super) fn sln(m: &mut Machine, v: &[Value]) -> Answer {
    let [cost, rest, life] = numbers(m, v)?;
    if life == 0.0 { Err(Error::Div0.into()) } else { num((cost - rest) / life) }
}

pub(super) fn syd(m: &mut Machine, v: &[Value]) -> Answer {
    let [cost, rest, life, period] = numbers(m, v)?;
    if life < 1.0 || period < 1.0 || period > life { Err(Error::Num.into()) } else { num((cost - rest) * (life - period + 1.0) * 2.0 / (life * (life + 1.0))) }
}

pub(super) fn db(m: &mut Machine, v: &[Value]) -> Answer {
    let [cost, rest, life, period, months] = numbers(m, v)?;
    let months = if v.len() > 4 { libm::trunc(months) } else { 12.0 };
    let (life, period) = (libm::trunc(life), libm::trunc(period));
    if cost < 0.0 || rest < 0.0 || life < 1.0 || period < 1.0 || life > 10_000.0 || !(1.0..=12.0).contains(&months) || period > life + (months < 12.0) as u8 as f64 {
        return Err(Error::Num.into());
    }
    if cost == 0.0 {
        return num(0.0);
    }
    // Three digits, as the function is defined
    let rate = libnumfmt::digits::round(1.0 - libm::pow(rest / cost, 1.0 / life), 3);
    let mut lost = cost * rate * months / 12.0;
    if period == 1.0 {
        return num(lost);
    }
    for _ in 2..period as u32 {
        lost += (cost - lost) * rate;
    }
    num(if period > life { (cost - lost) * rate * (12.0 - months) / 12.0 } else { (cost - lost) * rate })
}

pub(super) fn ddb(m: &mut Machine, v: &[Value]) -> Answer {
    let [cost, rest, life, period, factor] = numbers(m, v)?;
    let factor = if v.len() > 4 { factor } else { 2.0 };
    if cost < 0.0 || rest < 0.0 || life <= 0.0 || period < 1.0 || period > life || factor <= 0.0 {
        return Err(Error::Num.into());
    }
    let rate = (factor / life).min(1.0);
    let before = cost * libm::pow(1.0 - rate, period - 1.0);
    let before = if rate >= 1.0 { if period == 1.0 { cost } else { 0.0 } } else { before };
    num((before - (before * (1.0 - rate)).max(rest)).max(0.0))
}

pub(super) fn effect(m: &mut Machine, v: &[Value]) -> Answer {
    let [rate, count] = numbers(m, v)?;
    let count = libm::trunc(count);
    if rate <= 0.0 || count < 1.0 { Err(Error::Num.into()) } else { num(libm::pow(1.0 + rate / count, count) - 1.0) }
}

pub(super) fn nominal(m: &mut Machine, v: &[Value]) -> Answer {
    let [rate, count] = numbers(m, v)?;
    let count = libm::trunc(count);
    if rate <= 0.0 || count < 1.0 { Err(Error::Num.into()) } else { num((libm::pow(1.0 + rate, 1.0 / count) - 1.0) * count) }
}

pub(super) fn rri(m: &mut Machine, v: &[Value]) -> Answer {
    let [periods, present, future] = numbers(m, v)?;
    if periods <= 0.0 || present == 0.0 { Err(Error::Num.into()) } else { num(libm::pow(future / present, 1.0 / periods) - 1.0) }
}

pub(super) fn pduration(m: &mut Machine, v: &[Value]) -> Answer {
    let [rate, present, future] = numbers(m, v)?;
    if rate <= 0.0 || present <= 0.0 || future <= 0.0 { Err(Error::Num.into()) } else { num(libm::log(future / present) / libm::log1p(rate)) }
}

pub(super) fn fvschedule(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let start = single(m, args, 0, 0.0)?;
    of(num(m.list(&args[1..2])?.into_iter().fold(start, |sum, rate| sum * (1.0 + rate))))
}

/// Prices such as 1.02, which means 1 and 2/16.
fn dollar(m: &mut Machine, v: &[Value], to_fraction: bool) -> Answer {
    let [price, parts] = numbers(m, v)?;
    let parts = libm::trunc(parts);
    if parts < 0.0 {
        return Err(Error::Num.into());
    }
    if parts == 0.0 {
        return Err(Error::Div0.into());
    }
    let digits = libm::pow(10.0, libm::ceil(libm::log10(parts)));
    let whole = libm::trunc(price);
    num(whole + (price - whole) * if to_fraction { parts / digits } else { digits / parts })
}

pub(super) fn dollarde(m: &mut Machine, v: &[Value]) -> Answer {
    dollar(m, v, false)
}
pub(super) fn dollarfr(m: &mut Machine, v: &[Value]) -> Answer {
    dollar(m, v, true)
}
