//! Works out one formula.
use super::{find_name, Arg, Array, Place};
use crate::{collate, formula::{Expr, Operator}, functions::{self, Run}, place::{Area, At}, sheet::{Sheet, SheetId, State}, value::{Error, Value}, workbook::Workbook};
use alloc::{collections::BTreeMap, string::String, sync::Arc, vec::Vec};
use core::cmp::Ordering;

#[derive(PartialEq)]
pub(crate) enum Fail {
    /// The result is this error
    Error(Error),
    /// Another cell has to be calculated first
    Wait,
}

impl From<Error> for Fail {
    fn from(error: Error) -> Self {
        Fail::Error(error)
    }
}

pub(crate) type Answer<T = Value> = Result<T, Fail>;

/// More values than this are too many for one array.
const MOST: u64 = 4_000_000;
/// Names inside names
const DEEPEST: usize = 16;

/// A value to look for. Numbers and texts never meet.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Key {
    Number(u64),
    Text(String),
    Bool(bool),
}

impl Key {
    pub fn of(value: &Value) -> Option<Key> {
        Some(match value {
            Value::Number(n) => Key::Number(n.to_bits()),
            Value::Text(text) => Key::Text(text.to_lowercase()),
            Value::Bool(b) => Key::Bool(*b),
            _ => return None,
        })
    }
}

/// Lives as long as one calculation. A list is only made when all of its cells are right, and
/// they stay so until the end.
#[derive(Default)]
pub(crate) struct Search {
    /// For each row or column that was searched: the first place of each value
    pub lists: BTreeMap<(SheetId, Area), BTreeMap<Key, u32>>,
    pub random: u64,
}

pub(crate) struct Machine<'a> {
    pub book: &'a Workbook,
    pub place: Place,
    /// Areas count with all of their cells, not with the one beside the formula
    pub array: bool,
    /// Some cells are not right yet
    check: bool,
    pub search: &'a mut Search,
    needed: &'a mut Vec<Place>,
    names: usize,
}

impl<'a> Machine<'a> {
    pub fn new(book: &'a Workbook, place: Place, array: bool, check: bool, search: &'a mut Search, needed: &'a mut Vec<Place>) -> Self {
        Machine { book, place, array, check, search, needed, names: 0 }
    }

    pub fn sheet(&self, id: SheetId) -> Answer<&'a Sheet> {
        self.book.sheet(id).ok_or(Fail::Error(Error::Ref))
    }

    /// The value of a cell, once it is right.
    pub fn read(&mut self, id: SheetId, at: At) -> Answer {
        match self.sheet(id)?.cell(at) {
            Some(cell) if self.check && cell.state != State::Right => {
                self.needed.push((id, at));
                Err(Fail::Wait)
            }
            Some(cell) => Ok(cell.value.clone()),
            None => Ok(Value::Empty),
        }
    }

    /// Waits until every cell of an area is right.
    pub fn need(&mut self, id: SheetId, area: Area) -> Answer<&'a Sheet> {
        let sheet = self.sheet(id)?;
        if self.check {
            let before = self.needed.len();
            self.needed.extend(sheet.cells(area).filter(|c| c.1.state != State::Right).map(|c| (id, c.0)));
            if self.needed.len() > before {
                return Err(Fail::Wait);
            }
        }
        Ok(sheet)
    }

    pub fn evaluate(&mut self, tree: &Expr) -> Answer<Arg> {
        Ok(match tree {
            Expr::Number(n) => Arg::One(Value::number(*n)),
            Expr::Text(text) => Arg::One(Value::Text(text.clone())),
            Expr::Bool(value) => Arg::One(Value::Bool(*value)),
            Expr::Error(error) => Arg::One(Value::Error(*error)),
            Expr::Missing => Arg::Missing,
            Expr::Cell(sheet, _) | Expr::Area(sheet, ..) | Expr::Columns(sheet, ..) | Expr::Rows(sheet, ..) => {
                let (_, area) = tree.area().ok_or(Error::Ref)?;
                let id = sheet.unwrap_or(self.place.0);
                self.sheet(id)?;
                Arg::Area(id, area)
            }
            Expr::Name(sheet, name) => {
                let own = sheet.unwrap_or(self.place.0);
                let found = find_name(self.book, own, name).ok_or(Error::Name)?;
                let tree = found.formula.tree().ok_or(Error::Name)?;
                if self.names >= DEEPEST {
                    return Err(Error::Name.into());
                }
                self.names += 1;
                let result = self.evaluate(tree);
                self.names -= 1;
                result?
            }
            Expr::Array(rows, columns, values) => Arg::Many(Array::new(*rows, *columns, values.to_vec()).into()),
            Expr::Call(function, arguments) => return self.call(functions::run(*function), arguments),
            Expr::Unknown(..) => return Err(Error::Name.into()),
            Expr::Minus(one) => {
                let arg = self.evaluate(one)?;
                self.each(&[arg], &mut |m, v| Ok(Value::number(-m.number(&v[0])?)))?
            }
            Expr::Plus(one) => {
                // Changes nothing, not even a text
                let arg = self.evaluate(one)?;
                self.each(&[arg], &mut |_, v| Ok(v[0].clone()))?
            }
            Expr::Percent(one) => {
                let arg = self.evaluate(one)?;
                self.each(&[arg], &mut |m, v| Ok(Value::number(m.number(&v[0])? / 100.0)))?
            }
            Expr::Two(Operator::Common, one, other) => {
                let (one, other) = (self.evaluate(one)?, self.evaluate(other)?);
                match (one, other) {
                    (Arg::Area(a, one), Arg::Area(b, other)) if a == b => Arg::Area(a, one.common(&other).ok_or(Error::Null)?),
                    (Arg::One(Value::Error(e)), _) | (_, Arg::One(Value::Error(e))) => return Err(e.into()),
                    _ => return Err(Error::Value.into()),
                }
            }
            Expr::Two(Operator::Range, one, other) => {
                let (one, other) = (self.evaluate(one)?, self.evaluate(other)?);
                let ((a, one), (b, other)) = (self.reference(&one)?, self.reference(&other)?);
                if a != b {
                    return Err(Error::Value.into());
                }
                Arg::Area(a, one.with(&other))
            }
            Expr::Two(Operator::Union, one, other) => {
                let mut list = Vec::new();
                for part in [one, other] {
                    match self.evaluate(part)? {
                        Arg::Area(id, area) => list.push((id, area)),
                        Arg::Areas(more) => list.extend(more),
                        Arg::One(Value::Error(e)) => return Err(e.into()),
                        _ => return Err(Error::Value.into()),
                    }
                }
                Arg::Areas(list)
            }
            Expr::Two(operator, one, other) => {
                let args = [self.evaluate(one)?, self.evaluate(other)?];
                self.each(&args, &mut |m, v| m.two(*operator, &v[0], &v[1]))?
            }
            Expr::Paren(one) => self.evaluate(one)?,
        })
    }

    fn call(&mut self, run: Run, arguments: &[Expr]) -> Answer<Arg> {
        let arguments_of = |machine: &mut Self| arguments.iter().map(|a| match machine.evaluate(a) {
            // The function decides what an error means
            Err(Fail::Error(error)) => Ok(Arg::One(Value::Error(error))),
            other => other,
        }).collect::<Answer<Vec<Arg>>>();
        match run {
            Run::Each(function) => {
                let args = arguments_of(self)?;
                self.each(&args, &mut |m, v| {
                    match v.iter().find_map(|v| if let Value::Error(e) = v { Some(*e) } else { None }) {
                        Some(error) => Err(error.into()),
                        None => function(m, v),
                    }
                })
            }
            Run::Raw(function) => {
                let args = arguments_of(self)?;
                self.each(&args, &mut |m, v| function(m, v))
            }
            Run::Whole(function) => {
                let args = arguments_of(self)?;
                function(self, &args)
            }
            Run::Forced(function) => {
                let before = core::mem::replace(&mut self.array, true);
                let args = arguments_of(self);
                let result = args.and_then(|args| function(self, &args));
                self.array = before;
                result
            }
            Run::Lazy(function) => function(self, arguments),
        }
    }

    fn is_many(&self, arg: &Arg) -> bool {
        match arg {
            Arg::Many(array) => array.rows > 1 || array.columns > 1,
            Arg::Area(_, area) => self.array && area.first != area.last,
            _ => false,
        }
    }

    /// Calculates with single values. If an argument is an array, once for each of its values.
    pub fn each(&mut self, args: &[Arg], one: &mut dyn FnMut(&mut Self, &[Value]) -> Answer) -> Answer<Arg> {
        if !args.iter().any(|a| self.is_many(a)) {
            let values = args.iter().map(|a| self.value(a)).collect::<Answer<Vec<_>>>()?;
            return one(self, &values).map(Arg::One);
        }
        let arrays = args.iter().map(|a| self.array(a)).collect::<Answer<Vec<_>>>()?;
        let rows = arrays.iter().map(|a| a.rows).max().unwrap_or(1);
        let columns = arrays.iter().map(|a| a.columns).max().unwrap_or(1);
        let mut kept = arrays.iter().filter(|a| a.rows > 1).map(|a| if a.rows < rows { a.rows + 1 } else { a.kept() }).max().unwrap_or(1).min(rows);
        // The rest is only one value if no column differs from another
        if kept < rows && arrays.iter().any(|a| a.rows == 1 && a.columns > 1 || a.columns < columns && a.columns > 1) {
            kept = rows;
        }
        if kept as u64 * columns as u64 > MOST {
            return Err(Error::Num.into());
        }
        let mut answer = |machine: &mut Self, values: &[Value]| match one(machine, values) {
            Ok(value) => Ok(value),
            Err(Fail::Error(error)) => Ok(Value::Error(error)),
            Err(Fail::Wait) => Err(Fail::Wait),
        };
        let mut values = Vec::with_capacity(kept as usize * columns as usize);
        let mut row_of = Vec::with_capacity(arrays.len());
        for row in 0..kept {
            for column in 0..columns {
                row_of.clear();
                row_of.extend(arrays.iter().map(|a| a.spread(row, column)));
                values.push(answer(self, &row_of)?);
            }
        }
        let mut result = Array { rows, columns, values, rest: Value::Empty };
        if kept < rows {
            row_of.clear();
            row_of.extend(arrays.iter().map(|a| a.spread(rows - 1, 0)));
            result.rest = answer(self, &row_of)?;
        }
        Ok(Arg::Many(result.into()))
    }

    /// One value. Of an area it is the one in the row or column of the formula.
    pub fn value(&mut self, arg: &Arg) -> Answer {
        match arg {
            Arg::One(value) => Ok(value.clone()),
            Arg::Missing => Ok(Value::Empty),
            Arg::Many(array) => Ok(array.get(0, 0).clone()),
            Arg::Areas(_) => Err(Error::Value.into()),
            Arg::Area(id, area) if area.first == area.last || self.array => self.read(*id, area.first),
            Arg::Area(id, area) => {
                let own = self.place.1;
                let at = if area.first.column == area.last.column && (area.first.row..=area.last.row).contains(&own.row) {
                    At::new(own.row, area.first.column)
                } else if area.first.row == area.last.row && (area.first.column..=area.last.column).contains(&own.column) {
                    At::new(area.first.row, own.column)
                } else {
                    return Err(Error::Value.into());
                };
                self.read(*id, at)
            }
        }
    }

    /// The part of an area that can hold something.
    pub fn filled(&mut self, id: SheetId, area: Area) -> Answer<Area> {
        let last = match self.sheet(id)?.rows().next_back() {
            Some((row, _)) => row.clamp(area.first.row, area.last.row),
            None => area.first.row,
        };
        Ok(Area { first: area.first, last: At::new(last, area.last.column) })
    }

    pub fn array(&mut self, arg: &Arg) -> Answer<Array> {
        match arg {
            Arg::Many(array) => Ok((**array).clone()),
            Arg::Area(id, area) => {
                let filled = self.filled(*id, *area)?;
                if filled.count() > MOST {
                    return Err(Error::Num.into());
                }
                let sheet = self.need(*id, filled)?;
                let columns = area.columns();
                let mut values = alloc::vec![Value::Empty; filled.count() as usize];
                for (at, cell) in sheet.cells(filled) {
                    values[(at.row - area.first.row) as usize * columns as usize + (at.column - area.first.column) as usize] = cell.value.clone();
                }
                Ok(Array { rows: area.rows(), columns, values, rest: Value::Empty })
            }
            Arg::Areas(_) => Err(Error::Value.into()),
            _ => self.value(arg).map(Array::one),
        }
    }

    /// An argument that must be a reference.
    pub fn reference(&mut self, arg: &Arg) -> Answer<(SheetId, Area)> {
        match arg {
            Arg::Area(id, area) => Ok((*id, *area)),
            Arg::One(Value::Error(error)) => Err((*error).into()),
            _ => Err(Error::Value.into()),
        }
    }

    pub fn number(&self, value: &Value) -> Answer<f64> {
        coerce(self.book, value).map_err(Fail::Error)
    }

    pub fn text(&self, value: &Value) -> Answer<Arc<str>> {
        Ok(match value {
            Value::Text(text) => text.clone(),
            Value::Empty => Arc::from(""),
            Value::Number(n) => Arc::from(libnumfmt::general(*n, 20, self.book.locale)),
            Value::Bool(b) => Arc::from(crate::formula::names::boolean_name(*b, crate::Grammar::of_language(self.book.locale.language).words)),
            Value::Error(error) => return Err((*error).into()),
        })
    }

    pub fn truth(&self, value: &Value) -> Answer<bool> {
        match value {
            Value::Bool(b) => Ok(*b),
            Value::Number(n) => Ok(*n != 0.0),
            Value::Empty => Ok(false),
            Value::Error(error) => Err((*error).into()),
            Value::Text(text) => [crate::formula::Words::English, crate::Grammar::of_language(self.book.locale.language).words].into_iter().find_map(|w| crate::formula::names::boolean(text, w)).ok_or(Fail::Error(Error::Value)),
        }
    }

    fn two(&mut self, operator: Operator, one: &Value, other: &Value) -> Answer {
        if let Value::Error(error) = one {
            return Err((*error).into());
        }
        if let Value::Error(error) = other {
            return Err((*error).into());
        }
        let is = |fits: fn(Ordering) -> bool| Ok(Value::Bool(fits(compare(one, other))));
        match operator {
            Operator::Equal => return is(Ordering::is_eq),
            Operator::Not => return is(Ordering::is_ne),
            Operator::Less => return is(Ordering::is_lt),
            Operator::LessEqual => return is(Ordering::is_le),
            Operator::Greater => return is(Ordering::is_gt),
            Operator::GreaterEqual => return is(Ordering::is_ge),
            Operator::Join => {
                let text = String::from(&*self.text(one)?) + &self.text(other)?;
                // As long as a cell of Excel can be
                return if text.len() > 32_767 * 4 { Err(Error::Value.into()) } else { Ok(Value::Text(Arc::from(text))) };
            }
            _ => {}
        }
        let (a, b) = (self.number(one)?, self.number(other)?);
        Ok(Value::number(match operator {
            Operator::Add => add(a, b),
            Operator::Subtract => add(a, -b),
            Operator::Multiply => a * b,
            Operator::Divide if b == 0.0 => return Err(Error::Div0.into()),
            Operator::Divide => a / b,
            Operator::Power => power(a, b)?,
            _ => return Err(Error::Value.into()),
        }))
    }

    /// Visits the numbers of arguments like SUM does: texts and TRUE only count when they
    /// stand in the formula itself. The visitor also learns how often a number occurs.
    pub fn numbers(&mut self, args: &[Arg], visit: &mut dyn FnMut(f64, u64)) -> Answer<()> {
        self.visit(args, &mut |value, direct, times| {
            match value {
                Value::Number(n) => visit(*n, times),
                Value::Error(error) => return Err((*error).into()),
                Value::Empty if direct => visit(0.0, 1),
                Value::Bool(b) if direct => visit(*b as u8 as f64, 1),
                Value::Text(_) if direct => return Err(Error::Value.into()),
                _ => {}
            }
            Ok(())
        })
    }

    /// Visits every value that is not empty, and says if it stands in the formula itself.
    /// Texts there that are numbers come as numbers.
    pub fn visit(&mut self, args: &[Arg], visit: &mut dyn FnMut(&Value, bool, u64) -> Answer<()>) -> Answer<()> {
        for arg in args {
            match arg {
                Arg::One(value @ Value::Text(_)) => match self.number(value) {
                    Ok(number) => visit(&Value::Number(number), true, 1)?,
                    Err(_) => visit(value, true, 1)?,
                },
                Arg::One(value) => visit(value, true, 1)?,
                Arg::Missing => visit(&Value::Empty, true, 1)?,
                Arg::Many(array) => {
                    for value in array.values.iter().filter(|v| !v.is_empty()) {
                        visit(value, false, 1)?;
                    }
                    if array.others() > 0 && !array.rest.is_empty() {
                        visit(&array.rest, false, array.others())?;
                    }
                }
                Arg::Area(id, area) => {
                    for (_, cell) in self.need(*id, *area)?.cells(*area).filter(|c| !c.1.value.is_empty()) {
                        visit(&cell.value, false, 1)?;
                    }
                }
                Arg::Areas(list) => {
                    for (id, area) in list {
                        for (_, cell) in self.need(*id, *area)?.cells(*area).filter(|c| !c.1.value.is_empty()) {
                            visit(&cell.value, false, 1)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// All numbers as a list.
    pub fn list(&mut self, args: &[Arg]) -> Answer<Vec<f64>> {
        let mut list = Vec::new();
        let mut much = false;
        self.numbers(args, &mut |n, times| {
            much |= times > MOST;
            if !much {
                list.extend(core::iter::repeat_n(n, times as usize));
            }
        })?;
        if much { Err(Error::Num.into()) } else { Ok(list) }
    }

    pub fn random(&mut self) -> f64 {
        let mut x = self.search.random.max(1);
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.search.random = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A sum that is nothing but rounding noise is 0: 0.3-0.1-0.2.
pub(crate) fn add(a: f64, b: f64) -> f64 {
    let sum = a + b;
    if sum != 0.0 && (a < 0.0) != (b < 0.0) && near(a, -b) { 0.0 } else { sum }
}

/// Equal in the digits that count, about 15.
pub(crate) fn near(a: f64, b: f64) -> bool {
    a == b || libm::fabs(a - b) < libm::fabs(a) * (1.0 / (1u64 << 48) as f64) && (a < 0.0) == (b < 0.0)
}

pub(crate) fn power(a: f64, b: f64) -> Result<f64, Error> {
    if a == 0.0 && b == 0.0 {
        // As in Excel
        return Err(Error::Num);
    }
    if a == 0.0 && b < 0.0 {
        return Err(Error::Div0);
    }
    if b == 2.0 {
        return Ok(a * a);
    }
    let result = libm::pow(a, b);
    if result.is_nan() && a < 0.0 {
        // The third root of a negative number exists
        let root = 1.0 / b;
        if near(root, libm::round(root)) && libm::fmod(libm::round(root), 2.0) != 0.0 {
            return Ok(-libm::pow(-a, b));
        }
    }
    Ok(result)
}

/// The number that a value stands for in a calculation.
pub(crate) fn coerce(book: &Workbook, value: &Value) -> Result<f64, Error> {
    match value {
        Value::Number(n) => Ok(*n),
        Value::Bool(b) => Ok(*b as u8 as f64),
        Value::Empty => Ok(0.0),
        Value::Error(error) => Err(*error),
        Value::Text(text) => {
            let input = libnumfmt::input::read(text, book.locale, libm::floor(book.now) as i64).ok_or(Error::Value)?;
            let date = input.format.as_deref().is_some_and(|f| f.contains('y') || f.contains("mmm"));
            Ok(if date && book.from_1904 { input.number - 1462.0 } else { input.number })
        }
    }
}

/// Numbers come before texts, texts before FALSE and TRUE. An empty cell is 0, "" or FALSE.
pub(crate) fn compare(one: &Value, other: &Value) -> Ordering {
    let rank = |v: &Value| match v {
        Value::Empty => 0,
        Value::Number(_) => 1,
        Value::Text(_) => 2,
        Value::Bool(_) => 3,
        Value::Error(_) => 4,
    };
    let like = |v: &Value| match v {
        Value::Text(_) => Value::text(""),
        Value::Bool(_) => Value::Bool(false),
        _ => Value::Number(0.0),
    };
    match (one, other) {
        (Value::Empty, Value::Empty) => Ordering::Equal,
        (Value::Empty, _) => compare(&like(other), other),
        (_, Value::Empty) => compare(one, &like(one)),
        (Value::Number(a), Value::Number(b)) if near(*a, *b) => Ordering::Equal,
        (Value::Number(a), Value::Number(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
        (Value::Text(a), Value::Text(b)) => {
            if collate::same(a, b) {
                Ordering::Equal
            } else {
                collate::compare(a, b)
            }
        }
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        _ => rank(one).cmp(&rank(other)),
    }
}
