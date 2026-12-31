//! Averages, spread, ranks and lines through points.
use super::{math::{pairs, Sum}, num, of};
use crate::{calc::{near, Answer, Arg, Array, Machine}, value::{Error, Value}};
use alloc::vec::Vec;

/// The visitor for the functions with an A at the end: texts are 0, TRUE is 1.
fn all(m: &mut Machine, args: &[Arg]) -> Answer<Vec<f64>> {
    let mut list = Vec::new();
    m.visit(args, &mut |value, direct, times| {
        let number = match value {
            Value::Number(n) => *n,
            Value::Bool(b) => *b as u8 as f64,
            Value::Text(_) if direct => return Err(Error::Value.into()),
            Value::Error(error) => return Err((*error).into()),
            _ => 0.0,
        };
        if times > 4_000_000 {
            return Err(Error::Num.into());
        }
        list.extend(core::iter::repeat_n(number, times as usize));
        Ok(())
    })?;
    Ok(list)
}

fn numbers(m: &mut Machine, args: &[Arg], a: bool) -> Answer<Vec<f64>> {
    if a { all(m, args) } else { m.list(args) }
}

pub(super) fn mean(list: &[f64]) -> Answer<f64> {
    if list.is_empty() { Err(Error::Div0.into()) } else { Ok(Sum::of(list.iter().copied()) / list.len() as f64) }
}

pub(super) fn average(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let mut sum = Sum::default();
    m.numbers(args, &mut |n, times| sum.add(n, times))?;
    if sum.count == 0 { Err(Error::Div0.into()) } else { of(num(sum.value() / sum.count as f64)) }
}

pub(super) fn average_a(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let list = all(m, args)?;
    of(num(mean(&list)?))
}

pub(super) fn count(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let mut count = 0;
    m.visit(args, &mut |value, direct, times| {
        count += if matches!(value, Value::Number(_)) || direct && matches!(value, Value::Bool(_) | Value::Empty) { times } else { 0 };
        Ok(())
    })?;
    of(num(count as f64))
}

pub(super) fn count_a(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let mut count = 0;
    m.visit(args, &mut |_, _, times| {
        count += times;
        Ok(())
    })?;
    of(num(count as f64))
}

pub(super) fn count_blank(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (id, area) = m.reference(&args[0])?;
    let filled = m.need(id, area)?.cells(area).filter(|c| !matches!(&c.1.value, Value::Empty) && !matches!(&c.1.value, Value::Text(t) if t.is_empty())).count();
    of(num((area.count() - filled as u64) as f64))
}

fn extreme(m: &mut Machine, args: &[Arg], better: fn(f64, f64) -> bool) -> Answer<Arg> {
    let mut best: Option<f64> = None;
    m.numbers(args, &mut |n, _| {
        if best.is_none_or(|b| better(n, b)) {
            best = Some(n);
        }
    })?;
    of(num(best.unwrap_or(0.0)))
}

pub(super) fn max(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    extreme(m, args, |a, b| a > b)
}

pub(super) fn min(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    extreme(m, args, |a, b| a < b)
}

pub(super) fn max_a(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    of(num(all(m, args)?.into_iter().reduce(f64::max).unwrap_or(0.0)))
}

pub(super) fn min_a(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    of(num(all(m, args)?.into_iter().reduce(f64::min).unwrap_or(0.0)))
}

/// The sum of the distances from the mean to some power.
fn moment(list: &[f64], mean: f64, power: i32) -> f64 {
    Sum::of(list.iter().map(|n| (0..power).fold(1.0, |p, _| p * (n - mean))))
}

/// `sample`: only a part of everything was measured.
fn spread(m: &mut Machine, args: &[Arg], a: bool, sample: bool, root: bool) -> Answer<Arg> {
    let list = numbers(m, args, a)?;
    let count = list.len() as f64 - sample as u8 as f64;
    if count <= 0.0 {
        return Err(Error::Div0.into());
    }
    let variance = moment(&list, mean(&list)?, 2) / count;
    of(num(if root { libm::sqrt(variance) } else { variance }))
}

pub(super) fn stdev_s(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    spread(m, args, false, true, true)
}
pub(super) fn stdev_p(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    spread(m, args, false, false, true)
}
pub(super) fn stdev_a(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    spread(m, args, true, true, true)
}
pub(super) fn stdev_pa(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    spread(m, args, true, false, true)
}
pub(super) fn var_s(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    spread(m, args, false, true, false)
}
pub(super) fn var_p(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    spread(m, args, false, false, false)
}
pub(super) fn var_a(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    spread(m, args, true, true, false)
}
pub(super) fn var_pa(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    spread(m, args, true, false, false)
}

pub(super) fn devsq(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let list = m.list(args)?;
    if list.is_empty() {
        return Err(Error::Num.into());
    }
    of(num(moment(&list, mean(&list)?, 2)))
}

pub(super) fn avedev(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let list = m.list(args)?;
    if list.is_empty() {
        return Err(Error::Num.into());
    }
    let middle = mean(&list)?;
    of(num(Sum::of(list.iter().map(|n| libm::fabs(n - middle))) / list.len() as f64))
}

pub(super) fn geomean(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let list = m.list(args)?;
    if list.is_empty() || list.iter().any(|n| *n <= 0.0) {
        return Err(Error::Num.into());
    }
    of(num(libm::exp(Sum::of(list.iter().map(|n| libm::log(*n))) / list.len() as f64)))
}

pub(super) fn harmean(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let list = m.list(args)?;
    if list.is_empty() || list.iter().any(|n| *n <= 0.0) {
        return Err(Error::Num.into());
    }
    of(num(list.len() as f64 / Sum::of(list.iter().map(|n| 1.0 / n))))
}

pub(super) fn skew(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let list = m.list(args)?;
    let n = list.len() as f64;
    let middle = mean(&list)?;
    let deviation = libm::sqrt(moment(&list, middle, 2) / (n - 1.0));
    if n < 3.0 || deviation == 0.0 {
        return Err(Error::Div0.into());
    }
    of(num(n / ((n - 1.0) * (n - 2.0)) * moment(&list, middle, 3) / (deviation * deviation * deviation)))
}

pub(super) fn kurt(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let list = m.list(args)?;
    let n = list.len() as f64;
    let middle = mean(&list)?;
    let variance = moment(&list, middle, 2) / (n - 1.0);
    if n < 4.0 || variance == 0.0 {
        return Err(Error::Div0.into());
    }
    let first = n * (n + 1.0) / ((n - 1.0) * (n - 2.0) * (n - 3.0)) * moment(&list, middle, 4) / (variance * variance);
    of(num(first - 3.0 * (n - 1.0) * (n - 1.0) / ((n - 2.0) * (n - 3.0))))
}

fn sorted(m: &mut Machine, args: &[Arg]) -> Answer<Vec<f64>> {
    let mut list = m.list(args)?;
    list.sort_unstable_by(f64::total_cmp);
    Ok(list)
}

pub(super) fn median(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let list = sorted(m, args)?;
    if list.is_empty() {
        return Err(Error::Num.into());
    }
    of(num(part(&list, 0.5)))
}

/// The number at a part of the way through a sorted list.
/// The value at a part from 0 to 1 of a sorted list that is not empty.
pub(crate) fn part(list: &[f64], at: f64) -> f64 {
    between(list, at * (list.len() - 1) as f64)
}

fn between(list: &[f64], place: f64) -> f64 {
    let low = libm::floor(place).max(0.0) as usize;
    let rest = place - low as f64;
    let first = list[low.min(list.len() - 1)];
    let next = list[(low + 1).min(list.len() - 1)];
    first + rest * (next - first)
}

pub(super) fn mode(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let list = m.list(args)?;
    let mut order: Vec<usize> = (0..list.len()).collect();
    order.sort_by(|a, b| list[*a].total_cmp(&list[*b]).then(a.cmp(b)));
    // The first one of the list wins between equals
    let mut best: Option<(usize, usize)> = None;
    let mut start = 0;
    for end in 1..=order.len() {
        if end == order.len() || list[order[end]] != list[order[start]] {
            let (count, first) = (end - start, order[start]);
            if count > 1 && best.is_none_or(|b| count > b.0 || count == b.0 && first < b.1) {
                best = Some((count, first));
            }
            start = end;
        }
    }
    best.map_or(Err(Error::NotAvailable.into()), |b| of(num(list[b.1])))
}

fn second(m: &mut Machine, args: &[Arg]) -> Answer<f64> {
    let value = m.value(&args[1])?;
    m.number(&value)
}

pub(super) fn large(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    nth(m, args, true)
}
pub(super) fn small(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    nth(m, args, false)
}
fn nth(m: &mut Machine, args: &[Arg], from_end: bool) -> Answer<Arg> {
    let list = sorted(m, &args[..1])?;
    let wanted = m.array(&args[1])?;
    let one = |m: &Machine, value: &Value| -> Answer {
        let place = libm::ceil(m.number(value)?);
        if place < 1.0 || place > list.len() as f64 {
            return Err(Error::Num.into());
        }
        num(if from_end { list[list.len() - place as usize] } else { list[place as usize - 1] })
    };
    // SUM(LARGE(A1:A9,{1,2,3}))
    if matches!(args[1], Arg::Many(_)) && wanted.values.len() > 1 {
        let values = wanted.values.iter().map(|v| one(m, v)).collect::<Answer<Vec<_>>>()?;
        return Ok(Arg::Many(Array::new(wanted.rows, wanted.columns, values).into()));
    }
    let value = m.value(&args[1])?;
    of(one(m, &value))
}

fn percentile_of(list: &[f64], at: f64) -> Answer<Arg> {
    if list.is_empty() || !(0.0..=1.0).contains(&at) {
        return Err(Error::Num.into());
    }
    of(num(part(list, at)))
}

fn percentile_outside(list: &[f64], at: f64) -> Answer<Arg> {
    let place = at * (list.len() + 1) as f64;
    if list.is_empty() || at <= 0.0 || at >= 1.0 || place < 1.0 || place > list.len() as f64 {
        return Err(Error::Num.into());
    }
    of(num(between(list, place - 1.0)))
}

pub(super) fn percentile(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (list, at) = (sorted(m, &args[..1])?, second(m, args)?);
    percentile_of(&list, at)
}
pub(super) fn percentile_exc(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (list, at) = (sorted(m, &args[..1])?, second(m, args)?);
    percentile_outside(&list, at)
}
pub(super) fn quartile(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (list, at) = (sorted(m, &args[..1])?, second(m, args)?);
    percentile_of(&list, libm::trunc(at) / 4.0)
}
pub(super) fn quartile_exc(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (list, at) = (sorted(m, &args[..1])?, second(m, args)?);
    percentile_outside(&list, libm::trunc(at) / 4.0)
}

pub(super) fn percentrank(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (list, x) = (sorted(m, &args[..1])?, second(m, args)?);
    let digits = match args.get(2) {
        Some(arg) => m.value(arg).and_then(|v| m.number(&v))?,
        None => 3.0,
    };
    if list.is_empty() || digits < 1.0 {
        return Err(Error::Num.into());
    }
    if x < list[0] || x > list[list.len() - 1] {
        return Err(Error::NotAvailable.into());
    }
    if list.len() == 1 {
        return of(num(1.0));
    }
    let below = list.partition_point(|n| *n < x);
    let place = if list[below] == x { below as f64 } else { below as f64 - 1.0 + (x - list[below - 1]) / (list[below] - list[below - 1]) };
    of(num(libnumfmt::digits::cut(place / (list.len() - 1) as f64, digits.min(15.0) as i32, false)))
}

fn rank(m: &mut Machine, args: &[Arg], middle: bool) -> Answer<Arg> {
    let list = m.list(&args[1..2])?;
    let up = match args.get(2) {
        Some(arg) => m.value(arg).and_then(|v| m.number(&v))? != 0.0,
        None => false,
    };
    let result = m.each(&args[..1], &mut |m, v| {
        let x = m.number(&v[0])?;
        let equal = list.iter().filter(|n| **n == x).count();
        if equal == 0 {
            return Err(Error::NotAvailable.into());
        }
        let before = list.iter().filter(|n| if up { **n < x } else { **n > x }).count();
        num(before as f64 + 1.0 + if middle { (equal - 1) as f64 / 2.0 } else { 0.0 })
    });
    result
}
pub(super) fn rank_eq(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    rank(m, args, false)
}
pub(super) fn rank_avg(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    rank(m, args, true)
}

pub(super) fn trimmean(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (list, share) = (sorted(m, &args[..1])?, second(m, args)?);
    if !(0.0..1.0).contains(&share) || list.is_empty() {
        return Err(Error::Num.into());
    }
    let away = libm::floor(list.len() as f64 * share / 2.0) as usize;
    of(num(mean(&list[away..list.len() - away])?))
}

pub(super) fn frequency(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (list, limits) = (m.list(&args[..1])?, m.list(&args[1..2])?);
    let mut order: Vec<usize> = (0..limits.len()).collect();
    order.sort_by(|a, b| limits[*a].total_cmp(&limits[*b]));
    let mut counts = alloc::vec![0u32; limits.len() + 1];
    for n in list {
        let at = order.partition_point(|i| limits[*i] < n);
        counts[order.get(at).copied().unwrap_or(limits.len())] += 1;
    }
    Ok(Arg::Many(Array::new(counts.len() as u32, 1, counts.into_iter().map(|c| Value::Number(c as f64)).collect()).into()))
}

/// Means and sums of the squares of x, of y and of both.
struct Line {
    count: f64,
    x: f64,
    y: f64,
    xx: f64,
    yy: f64,
    xy: f64,
}

/// `args`: y first, then x, as in SLOPE.
fn line(m: &mut Machine, args: &[Arg]) -> Answer<Line> {
    let list = pairs(m, &args[0], &args[1])?;
    if list.is_empty() {
        return Err(Error::Div0.into());
    }
    let count = list.len() as f64;
    let y = Sum::of(list.iter().map(|p| p.0)) / count;
    let x = Sum::of(list.iter().map(|p| p.1)) / count;
    Ok(Line {
        count,
        x,
        y,
        xx: Sum::of(list.iter().map(|p| (p.1 - x) * (p.1 - x))),
        yy: Sum::of(list.iter().map(|p| (p.0 - y) * (p.0 - y))),
        xy: Sum::of(list.iter().map(|p| (p.0 - y) * (p.1 - x))),
    })
}

fn divide(a: f64, b: f64) -> Answer<Arg> {
    if b == 0.0 { Err(Error::Div0.into()) } else { of(num(a / b)) }
}

pub(super) fn slope(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let l = line(m, args)?;
    divide(l.xy, l.xx)
}
pub(super) fn intercept(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let l = line(m, args)?;
    if l.xx == 0.0 { Err(Error::Div0.into()) } else { of(num(crate::calc::add(l.y, -(l.xy / l.xx * l.x)))) }
}
pub(super) fn correl(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let l = line(m, args)?;
    divide(l.xy, libm::sqrt(l.xx) * libm::sqrt(l.yy))
}
pub(super) fn rsq(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let l = line(m, args)?;
    divide(l.xy * l.xy, l.xx * l.yy)
}
pub(super) fn covar(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let l = line(m, args)?;
    divide(l.xy, l.count)
}
pub(super) fn covar_s(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let l = line(m, args)?;
    divide(l.xy, l.count - 1.0)
}
pub(super) fn steyx(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let l = line(m, args)?;
    if l.count < 3.0 || l.xx == 0.0 {
        return Err(Error::Div0.into());
    }
    let rest = l.yy - l.xy * l.xy / l.xx;
    of(num(libm::sqrt((if near(l.yy, l.xy * l.xy / l.xx) { 0.0 } else { rest }) / (l.count - 2.0))))
}
pub(super) fn forecast(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let l = line(m, &args[1..])?;
    if l.xx == 0.0 {
        return Err(Error::Div0.into());
    }
    m.each(&args[..1], &mut |m, v| num(l.y + l.xy / l.xx * (m.number(&v[0])? - l.x)))
}
