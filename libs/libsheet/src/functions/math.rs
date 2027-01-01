//! Rounding, powers, whole numbers, matrices and sums.
use super::{num, of};
use crate::{calc::{add, near, Answer, Arg, Array, Fail, Machine}, formula::Expr, value::{Error, Value}};
use alloc::vec::Vec;
use libnumfmt::digits;

/// A sum that keeps the small parts, whose noise becomes 0.
#[derive(Clone, Default)]
pub(crate) struct Sum {
    sum: f64,
    rest: f64,
    largest: f64,
    pub count: u64,
}

impl Sum {
    pub fn add(&mut self, number: f64, times: u64) {
        let number = number * times as f64;
        let next = self.sum + number;
        self.rest += if libm::fabs(self.sum) >= libm::fabs(number) { (self.sum - next) + number } else { (number - next) + self.sum };
        self.sum = next;
        self.largest = self.largest.max(libm::fabs(number));
        self.count += times;
    }
    /// The sum of both.
    pub fn join(&mut self, other: &Sum) {
        let largest = self.largest.max(other.largest);
        self.add(other.sum, 1);
        self.rest += other.rest;
        (self.largest, self.count) = (largest, self.count - 1 + other.count);
    }
    pub fn value(&self) -> f64 {
        let sum = if self.rest.is_finite() { self.sum + self.rest } else { self.sum };
        if libm::fabs(sum) < self.largest * (1.0 / (1u64 << 50) as f64) { 0.0 } else { sum }
    }
    pub fn of(list: impl IntoIterator<Item = f64>) -> f64 {
        let mut sum = Sum::default();
        list.into_iter().for_each(|n| sum.add(n, 1));
        sum.value()
    }
}

pub(super) fn sum(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let mut sum = Sum::default();
    m.numbers(args, &mut |n, times| sum.add(n, times))?;
    of(num(sum.value()))
}

pub(super) fn sumsq(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let mut sum = Sum::default();
    m.numbers(args, &mut |n, times| sum.add(n * n, times))?;
    of(num(sum.value()))
}

pub(super) fn product(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (mut product, mut any) = (1.0, false);
    m.numbers(args, &mut |n, times| {
        product *= if times == 1 { n } else { libm::pow(n, times as f64) };
        any = true;
    })?;
    of(num(if any { product } else { 0.0 }))
}

/// A quotient that is a whole number except for noise becomes one.
fn steps(quotient: f64) -> f64 {
    let whole = libm::round(quotient);
    if near(quotient, whole) { whole } else { quotient }
}

pub(super) fn ceiling(m: &mut Machine, v: &[Value]) -> Answer {
    let (x, step) = (m.number(&v[0])?, m.number(&v[1])?);
    match () {
        _ if step == 0.0 || x == 0.0 => num(0.0),
        _ if x > 0.0 && step < 0.0 => Err(Error::Num.into()),
        _ => num(step * libm::ceil(steps(x / step))),
    }
}

pub(super) fn floor(m: &mut Machine, v: &[Value]) -> Answer {
    let (x, step) = (m.number(&v[0])?, m.number(&v[1])?);
    match () {
        _ if x == 0.0 => num(0.0),
        _ if step == 0.0 => Err(Error::Div0.into()),
        _ if x > 0.0 && step < 0.0 => Err(Error::Num.into()),
        _ => num(step * libm::floor(steps(x / step))),
    }
}

/// CEILING.MATH and FLOOR.MATH: the sign of the step does not matter.
fn to_step(m: &mut Machine, v: &[Value], up: bool) -> Answer {
    let x = m.number(&v[0])?;
    let step = match v.get(1) {
        Some(Value::Empty) | None => 1.0,
        Some(step) => libm::fabs(m.number(step)?),
    };
    let away = v.get(2).map_or(Ok(0.0), |v| m.number(v))? != 0.0;
    if step == 0.0 || x == 0.0 {
        return num(0.0);
    }
    let quotient = steps(x / step);
    num(step * if up != (x < 0.0 && away) { libm::ceil(quotient) } else { libm::floor(quotient) })
}

pub(super) fn ceiling_math(m: &mut Machine, v: &[Value]) -> Answer {
    to_step(m, v, true)
}

pub(super) fn floor_math(m: &mut Machine, v: &[Value]) -> Answer {
    to_step(m, v, false)
}

fn places(m: &Machine, v: &[Value]) -> Answer<i32> {
    Ok(v.get(1).map_or(Ok(0.0), |v| m.number(v))?.clamp(-400.0, 400.0) as i32)
}

pub(super) fn round(m: &mut Machine, v: &[Value]) -> Answer {
    num(digits::round(m.number(&v[0])?, places(m, v)?))
}

pub(super) fn round_up(m: &mut Machine, v: &[Value]) -> Answer {
    num(digits::cut(m.number(&v[0])?, places(m, v)?, true))
}

pub(super) fn round_down(m: &mut Machine, v: &[Value]) -> Answer {
    num(digits::cut(m.number(&v[0])?, places(m, v)?, false))
}

pub(super) fn even(x: f64) -> f64 {
    let up = 2.0 * libm::ceil(steps(libm::fabs(x) / 2.0));
    if x < 0.0 { -up } else { up }
}

pub(super) fn odd(x: f64) -> f64 {
    let up = 2.0 * libm::ceil(steps((libm::fabs(x) - 1.0) / 2.0)).max(0.0) + 1.0;
    if x < 0.0 { -up } else { up }
}

pub(super) fn modulo(m: &mut Machine, v: &[Value]) -> Answer {
    let (x, by) = (m.number(&v[0])?, m.number(&v[1])?);
    if by == 0.0 {
        return Err(Error::Div0.into());
    }
    let quotient = x / by;
    if near(quotient, libm::round(quotient)) && libm::fabs(quotient) < 1e15 {
        return num(0.0);
    }
    let rest = libm::fmod(x, by);
    num(if rest != 0.0 && (rest < 0.0) != (by < 0.0) { rest + by } else { rest })
}

pub(super) fn mround(m: &mut Machine, v: &[Value]) -> Answer {
    let (x, step) = (m.number(&v[0])?, m.number(&v[1])?);
    match () {
        _ if step == 0.0 || x == 0.0 => num(0.0),
        _ if (x < 0.0) != (step < 0.0) => Err(Error::Num.into()),
        _ => num(step * libm::floor(steps(x / step + 0.5))),
    }
}

pub(super) fn quotient(m: &mut Machine, v: &[Value]) -> Answer {
    let (x, by) = (m.number(&v[0])?, m.number(&v[1])?);
    if by == 0.0 { Err(Error::Div0.into()) } else { num(libm::trunc(steps(x / by))) }
}

/// n × (n - step) × …
pub(super) fn factorial(x: f64, step: f64) -> Answer<f64> {
    let mut n = libm::trunc(x);
    if n < 0.0 || n > 300.0 {
        return Err(Error::Num.into());
    }
    let mut product = 1.0;
    while n > 1.0 {
        product *= n;
        n -= step;
    }
    if product.is_finite() { Ok(product) } else { Err(Error::Num.into()) }
}

pub(super) fn combinations(n: f64, k: f64) -> Answer<f64> {
    let (n, k) = (libm::trunc(n), libm::trunc(k));
    if n < 0.0 || k < 0.0 || k > n {
        return Err(Error::Num.into());
    }
    let k = k.min(n - k);
    if k > 100_000.0 {
        return Err(Error::Num.into());
    }
    let mut result = 1.0;
    for i in 1..=k as u32 {
        result = result * (n - k + i as f64) / i as f64;
        if result < 9e15 {
            result = libm::round(result);
        }
    }
    Ok(result)
}

pub(super) fn permutations(n: f64, k: f64) -> Answer<f64> {
    let (n, k) = (libm::trunc(n), libm::trunc(k));
    if n < 0.0 || k < 0.0 || k > n || k > 100_000.0 {
        return Err(Error::Num.into());
    }
    Ok((0..k as u32).fold(1.0, |p, i| p * (n - i as f64)))
}

fn whole_numbers(m: &mut Machine, args: &[Arg]) -> Answer<Vec<f64>> {
    let list = m.list(args)?;
    if list.is_empty() || list.iter().any(|n| *n < 0.0 || *n >= 9_007_199_254_740_992.0) {
        return Err(Error::Num.into());
    }
    Ok(list.into_iter().map(libm::trunc).collect())
}

fn gcd_of(mut a: f64, mut b: f64) -> f64 {
    while b != 0.0 {
        (a, b) = (b, libm::fmod(a, b));
    }
    a
}

pub(super) fn gcd(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    of(num(whole_numbers(m, args)?.into_iter().fold(0.0, gcd_of)))
}

pub(super) fn lcm(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let list = whole_numbers(m, args)?;
    if list.contains(&0.0) {
        return of(num(0.0));
    }
    let result = list.into_iter().fold(1.0, |a, b| a / gcd_of(a, b) * b);
    if result >= 9_007_199_254_740_992.0 { Err(Error::Num.into()) } else { of(num(result)) }
}

pub(super) fn multinomial(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (mut result, mut total) = (1.0, 0.0);
    for n in m.list(args)? {
        let n = libm::trunc(n);
        if n < 0.0 {
            return Err(Error::Num.into());
        }
        total += n;
        result *= combinations(total, n)?;
    }
    of(num(result))
}

pub(super) fn series(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let mut part = |at: usize| m.value(&args[at]).and_then(|v| m.number(&v));
    let (x, start, step) = (part(0)?, part(1)?, part(2)?);
    let mut sum = Sum::default();
    for (i, factor) in m.list(&args[3..])?.into_iter().enumerate() {
        sum.add(factor * libm::pow(x, start + i as f64 * step), 1);
    }
    of(num(sum.value()))
}

pub(super) fn sumproduct(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let arrays = args.iter().map(|a| m.array(a)).collect::<Answer<Vec<_>>>()?;
    let (rows, columns) = (arrays[0].rows, arrays[0].columns);
    if arrays.iter().any(|a| (a.rows, a.columns) != (rows, columns)) {
        return Err(Error::Value.into());
    }
    let factor = |value: &Value| match value {
        Value::Number(n) => Ok(*n),
        Value::Error(error) => Err(Fail::Error(*error)),
        _ => Ok(0.0),
    };
    let kept = arrays.iter().map(Array::kept).max().unwrap_or(0);
    let mut sum = Sum::default();
    for row in 0..kept {
        for column in 0..columns {
            let mut product = 1.0;
            for array in &arrays {
                product *= factor(array.get(row, column))?;
            }
            sum.add(product, 1);
        }
    }
    if kept < rows {
        let mut product = 1.0;
        for array in &arrays {
            product *= factor(&array.rest)?;
        }
        sum.add(product, (rows - kept) as u64 * columns as u64);
    }
    of(num(sum.value()))
}

/// Pairs of numbers of two arrays with the same size. Pairs with a text or an empty cell do not count.
pub(super) fn pairs(m: &mut Machine, one: &Arg, other: &Arg) -> Answer<Vec<(f64, f64)>> {
    let (a, b) = (m.array(one)?, m.array(other)?);
    if a.rows as u64 * a.columns as u64 != b.rows as u64 * b.columns as u64 {
        return Err(Error::NotAvailable.into());
    }
    let mut pairs = Vec::new();
    for (x, y) in a.values.iter().zip(&b.values) {
        match (x, y) {
            (Value::Error(error), _) | (_, Value::Error(error)) => return Err((*error).into()),
            (Value::Number(x), Value::Number(y)) => pairs.push((*x, *y)),
            _ => {}
        }
    }
    Ok(pairs)
}

pub(super) fn of_pairs(m: &mut Machine, args: &[Arg], each: fn(f64, f64) -> f64) -> Answer<Arg> {
    of(num(Sum::of(pairs(m, &args[0], &args[1])?.into_iter().map(|(x, y)| each(x, y)))))
}

/// The numbers of a matrix, row by row. Anything else is an error.
fn matrix(m: &mut Machine, arg: &Arg) -> Answer<(usize, usize, Vec<f64>)> {
    let array = m.array(arg)?;
    if array.others() > 0 {
        return Err(Error::Value.into());
    }
    let numbers = array.values.iter().map(|v| match v {
        Value::Number(n) => Ok(*n),
        Value::Error(error) => Err(Fail::Error(*error)),
        _ => Err(Fail::Error(Error::Value)),
    }).collect::<Answer<_>>()?;
    Ok((array.rows as usize, array.columns as usize, numbers))
}

fn give(rows: usize, columns: usize, numbers: Vec<f64>) -> Answer<Arg> {
    Ok(Arg::Many(Array::new(rows as u32, columns as u32, numbers.into_iter().map(Value::number).collect()).into()))
}

pub(super) fn mmult(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let ((rows, shared, a), (other, columns, b)) = (matrix(m, &args[0])?, matrix(m, &args[1])?);
    if shared != other || (rows * columns) as u64 * shared as u64 > 200_000_000 {
        return Err(Error::Value.into());
    }
    let mut result = Vec::with_capacity(rows * columns);
    for row in 0..rows {
        for column in 0..columns {
            result.push(Sum::of((0..shared).map(|i| a[row * shared + i] * b[i * columns + column])));
        }
    }
    give(rows, columns, result)
}

/// Makes a triangle, and does the same with `other`. Returns the determinant.
fn solve(size: usize, a: &mut [f64], other: &mut [f64]) -> f64 {
    let mut determinant = 1.0;
    for column in 0..size {
        let best = (column..size).max_by(|x, y| libm::fabs(a[x * size + column]).total_cmp(&libm::fabs(a[y * size + column]))).unwrap_or(column);
        if a[best * size + column] == 0.0 {
            return 0.0;
        }
        if best != column {
            determinant = -determinant;
            for i in 0..size {
                a.swap(best * size + i, column * size + i);
                if !other.is_empty() {
                    other.swap(best * size + i, column * size + i);
                }
            }
        }
        let pivot = a[column * size + column];
        determinant *= pivot;
        for row in (if other.is_empty() { column + 1 } else { 0 })..size {
            let factor = a[row * size + column] / pivot;
            if row == column || factor == 0.0 {
                continue;
            }
            for i in 0..size {
                a[row * size + i] = if i == column { 0.0 } else { a[row * size + i] - factor * a[column * size + i] };
                if !other.is_empty() {
                    other[row * size + i] -= factor * other[column * size + i];
                }
            }
        }
    }
    determinant
}

pub(super) fn mdeterm(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (rows, columns, mut a) = matrix(m, &args[0])?;
    if rows != columns || rows > 500 {
        return Err(Error::Value.into());
    }
    let whole = a.iter().all(|n| *n == libm::trunc(*n));
    let result = solve(rows, &mut a, &mut []);
    // The determinant of whole numbers is whole
    num(if whole && libm::fabs(result) < 1e12 { libm::round(result) } else { result }).map(Arg::One)
}

pub(super) fn minverse(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (rows, columns, mut a) = matrix(m, &args[0])?;
    if rows != columns || rows > 500 {
        return Err(Error::Value.into());
    }
    let mut result: Vec<f64> = (0..rows * rows).map(|i| (i % (rows + 1) == 0) as u8 as f64).collect();
    if solve(rows, &mut a, &mut result) == 0.0 {
        return Err(Error::Num.into());
    }
    for row in 0..rows {
        let pivot = a[row * rows + row];
        result[row * rows..(row + 1) * rows].iter_mut().for_each(|n| *n /= pivot);
    }
    give(rows, rows, result)
}

pub(super) fn transpose(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let array = m.array(&args[0])?;
    Ok(Arg::Many(array.turned().into()))
}

pub(super) fn sequence(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let mut part = |at: usize| match args.get(at) {
        None | Some(Arg::Missing) => Ok(1.0),
        Some(arg) => m.value(arg).and_then(|v| m.number(&v)),
    };
    let (rows, columns, start, step) = (libm::trunc(part(0)?), libm::trunc(part(1)?), part(2)?, part(3)?);
    if rows < 1.0 || columns < 1.0 || rows * columns > 1_000_000.0 {
        return Err(Error::Value.into());
    }
    give(rows as usize, columns as usize, (0..(rows * columns) as u32).map(|i| add(start, i as f64 * step)).collect())
}

/// SUBTOTAL and AGGREGATE leave out other subtotals and hidden rows, so they look at the cells.
fn visible(m: &mut Machine, args: &[Arg], hidden_too: bool, filtered: bool, nested: bool, errors: bool) -> Answer<Vec<Value>> {
    let mut found = Vec::new();
    for arg in args {
        let areas = match arg {
            Arg::Area(id, area) => alloc::vec![(*id, *area)],
            Arg::Areas(list) => list.clone(),
            Arg::One(Value::Error(error)) => return Err((*error).into()),
            _ => return Err(Error::Value.into()),
        };
        for (id, area) in areas {
            let sheet = m.need(id, area)?;
            for (row, r) in sheet.rows().skip_while(|r| r.0 < area.first.row).take_while(|r| r.0 <= area.last.row) {
                if !filtered && r.filtered || !hidden_too && r.hidden {
                    continue;
                }
                let _ = row;
                for (_, cell) in r.between(area.first.column, area.last.column) {
                    let subtotal = || cell.formula.as_ref().and_then(|f| f.tree()).is_some_and(|tree| {
                        let mut found = false;
                        tree.each(&mut |e| found |= matches!(e, Expr::Call(f, _) if matches!(f.definition().english, "SUBTOTAL" | "AGGREGATE")));
                        found
                    });
                    if cell.value.is_empty() || !nested && subtotal() || !errors && matches!(cell.value, Value::Error(_)) {
                        continue;
                    }
                    found.push(cell.value.clone());
                }
            }
        }
    }
    Ok(found)
}

pub(super) fn subtotal(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let kind = m.value(&args[0]).and_then(|v| m.number(&v))? as i32;
    let (which, hidden_too) = if kind > 100 { (kind - 100, false) } else { (kind, true) };
    if !(1..=11).contains(&which) {
        return Err(Error::Value.into());
    }
    let values = visible(m, &args[1..], hidden_too, false, false, true)?;
    summary(m, which, values, None)
}

pub(super) fn aggregate(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let mut part = |at: usize| m.value(&args[at]).and_then(|v| m.number(&v));
    let (which, option) = (part(0)? as i32, part(1)? as i32);
    if !(1..=19).contains(&which) || !(0..=7).contains(&option) {
        return Err(Error::Value.into());
    }
    let (list, extra) = if which >= 14 {
        let extra = args.get(3).ok_or(Error::Value)?;
        (&args[2..3], Some(m.value(extra).and_then(|v| m.number(&v))?))
    } else {
        (&args[2..], None)
    };
    let hidden = !matches!(option, 1 | 3 | 5 | 7);
    let errors = !matches!(option, 2 | 3 | 6 | 7);
    // Arrays are only allowed for the ones with a number behind them
    let values = match (&list[0], extra) {
        (Arg::Many(array), Some(_)) => array.values.iter().filter(|v| !v.is_empty() && (errors || !matches!(v, Value::Error(_)))).cloned().collect(),
        _ => visible(m, list, hidden, false, option > 3, errors)?,
    };
    summary(m, which, values, extra)
}

fn summary(m: &mut Machine, which: i32, values: Vec<Value>, extra: Option<f64>) -> Answer<Arg> {
    let rows = values.len() as u32;
    let mut args = alloc::vec![Arg::Many(Array::new(rows, 1, values).into())];
    args.extend(extra.map(|n| Arg::One(Value::Number(n))));
    let name = ["AVERAGE", "COUNT", "COUNTA", "MAX", "MIN", "PRODUCT", "STDEV", "STDEVP", "SUM", "VAR", "VARP", "MEDIAN", "MODE", "LARGE", "SMALL", "PERCENTILE", "QUARTILE", "PERCENTILE.EXC", "QUARTILE.EXC"][which as usize - 1];
    match crate::formula::Function::english(name).map(super::run) {
        Some(super::Run::Whole(function)) => function(m, &args),
        _ => Err(Error::Value.into()),
    }
}
