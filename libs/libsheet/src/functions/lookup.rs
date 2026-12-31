//! Finding values, and references to other cells.
use super::{num, of};
use crate::{calc::{compare, fits, has_pattern, Answer, Arg, Array, Fail, Key, Machine}, formula::{self, Expr}, place::{Area, At, COLUMNS, ROWS}, sheet::SheetId, value::{Error, Value}};
use alloc::{collections::BTreeMap, string::String, sync::Arc, vec::Vec};
use core::cmp::Ordering;

/// A row or column to search in: cells of a sheet, or part of an array.
enum Line {
    Cells(SheetId, Area),
    List(Vec<Value>),
}

/// How a search goes on when the value itself is not there.
#[derive(Clone, Copy, PartialEq)]
enum Near {
    No,
    Smaller,
    Larger,
    Pattern,
}

impl Line {
    fn len(&self) -> u32 {
        match self {
            Line::Cells(_, area) => area.rows().max(area.columns()),
            Line::List(list) => list.len() as u32,
        }
    }
    /// The values that are not empty, with their places.
    fn each(&self, m: &mut Machine, visit: &mut dyn FnMut(u32, &Value) -> bool) -> Answer<()> {
        match self {
            Line::Cells(id, area) => {
                for (at, cell) in m.need(*id, *area)?.cells(*area) {
                    if !cell.value.is_empty() && !visit(at.row - area.first.row + at.column - area.first.column, &cell.value) {
                        break;
                    }
                }
            }
            Line::List(list) => {
                for (at, value) in list.iter().enumerate() {
                    if !value.is_empty() && !visit(at as u32, value) {
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    fn exact(&self, m: &mut Machine, wanted: &Value, patterns: bool) -> Answer<Option<u32>> {
        if let (Value::Text(text), true) = (wanted, patterns) {
            if has_pattern(text) {
                let mut found = None;
                self.each(m, &mut |at, value| {
                    if matches!(value, Value::Text(t) if fits(text, t)) {
                        found = Some(at);
                    }
                    found.is_none()
                })?;
                return Ok(found);
            }
        }
        let Some(key) = Key::of(wanted) else { return Ok(None) };
        if let Line::Cells(id, area) = self {
            // Many formulas search the same cells
            if self.len() > 32 {
                m.need(*id, *area)?;
                if !m.search.lists.contains_key(&(*id, *area)) {
                    let mut list = BTreeMap::new();
                    self.each(m, &mut |at, value| {
                        if let Some(key) = Key::of(value) {
                            list.entry(key).or_insert(at);
                        }
                        true
                    })?;
                    m.search.lists.insert((*id, *area), list);
                }
                return Ok(m.search.lists.get(&(*id, *area)).and_then(|l| l.get(&key)).copied());
            }
        }
        let mut found = None;
        self.each(m, &mut |at, value| {
            if Key::of(value).as_ref() == Some(&key) {
                found = Some(at);
            }
            found.is_none()
        })?;
        Ok(found)
    }

    /// The last value of a sorted line that is not beyond the wanted one.
    fn sorted(&self, m: &mut Machine, wanted: &Value, down: bool) -> Answer<Option<u32>> {
        let kind = core::mem::discriminant(wanted);
        let mut list: Vec<(u32, Value)> = Vec::new();
        self.each(m, &mut |at, value| {
            if core::mem::discriminant(value) == kind {
                list.push((at, value.clone()));
            }
            true
        })?;
        let end = list.partition_point(|(_, v)| {
            let order = compare(v, wanted);
            if down { order.is_ge() } else { order.is_le() }
        });
        if end == 0 {
            return Ok(None);
        }
        // Going down, the first of several equal values counts
        let mut at = end - 1;
        while down && at > 0 && compare(&list[at - 1].1, &list[at].1).is_eq() {
            at -= 1;
        }
        Ok(Some(list[at].0))
    }

    /// Looks at every value, for XLOOKUP and XMATCH.
    fn best(&self, m: &mut Machine, wanted: &Value, near: Near, last: bool) -> Answer<Option<u32>> {
        if !last && matches!(near, Near::No | Near::Pattern) {
            return self.exact(m, wanted, near == Near::Pattern);
        }
        let mut best: Option<(u32, Value)> = None;
        self.each(m, &mut |at, value| {
            if near == Near::Pattern {
                if let (Value::Text(w), Value::Text(v)) = (wanted, value) {
                    if fits(w, v) {
                        best = Some((at, value.clone()));
                    }
                    return true;
                }
            }
            if core::mem::discriminant(value) != core::mem::discriminant(wanted) {
                return true;
            }
            let order = compare(value, wanted);
            let allowed = match near {
                Near::Smaller => order.is_le(),
                Near::Larger => order.is_ge(),
                _ => order.is_eq(),
            };
            let better = match &best {
                None => true,
                Some((_, b)) => match compare(value, b) {
                    Ordering::Equal => last,
                    Ordering::Greater => near == Near::Smaller,
                    Ordering::Less => near == Near::Larger,
                },
            };
            if allowed && better {
                best = Some((at, value.clone()));
            }
            true
        })?;
        Ok(best.map(|b| b.0))
    }
}

/// One column (or row) of a table.
fn line(m: &mut Machine, table: &Arg, at: u32, column: bool) -> Answer<Line> {
    match table {
        Arg::Area(id, area) => {
            let mut part = *area;
            if column {
                part.first.column += at;
                part.last.column = part.first.column;
            } else {
                part.first.row += at;
                part.last.row = part.first.row;
            }
            Ok(Line::Cells(*id, part))
        }
        _ => {
            let array = m.array(table)?;
            Ok(Line::List(if column { (0..array.kept()).map(|r| array.get(r, at).clone()).collect() } else { (0..array.columns).map(|c| array.get(at, c).clone()).collect() }))
        }
    }
}

fn size(m: &mut Machine, table: &Arg) -> Answer<(u32, u32)> {
    match table {
        Arg::Area(_, area) => Ok((area.rows(), area.columns())),
        Arg::One(Value::Error(error)) => Err((*error).into()),
        _ => m.array(table).map(|a| (a.rows, a.columns)),
    }
}

/// One element, as a reference if the table is one.
fn element(m: &mut Machine, table: &Arg, row: u32, column: u32) -> Answer<Arg> {
    match table {
        Arg::Area(id, area) => Ok(Arg::Area(*id, Area::cell(At::new(area.first.row + row, area.first.column + column)))),
        _ => m.array(table).map(|a| Arg::One(a.get(row, column).clone())),
    }
}

fn number_of(m: &mut Machine, arg: Option<&Arg>, other: f64) -> Answer<f64> {
    match arg {
        None | Some(Arg::Missing) => Ok(other),
        Some(arg) => {
            let value = m.value(arg)?;
            m.number(&value)
        }
    }
}

fn table_lookup(m: &mut Machine, args: &[Arg], column: bool) -> Answer<Arg> {
    let (rows, columns) = size(m, &args[1])?;
    let limit = if column { columns } else { rows };
    let search = line(m, &args[1], 0, column)?;
    let sorted = match args.get(3) {
        None => true,
        Some(Arg::Missing) => false,
        Some(arg) => m.value(arg).and_then(|v| m.truth(&v))?,
    };
    let table = args[1].clone();
    m.each(&[args[0].clone(), args[2].clone()], &mut |m, v| {
        if let Some(Value::Error(error)) = v.iter().find(|v| matches!(v, Value::Error(_))) {
            return Err((*error).into());
        }
        let place = libm::trunc(m.number(&v[1])?);
        if place < 1.0 {
            return Err(Error::Value.into());
        }
        if place > limit as f64 {
            return Err(Error::Ref.into());
        }
        // An empty cell looks for 0
        let wanted = if v[0].is_empty() { Value::Number(0.0) } else { v[0].clone() };
        let found = if sorted { search.sorted(m, &wanted, false)? } else { search.exact(m, &wanted, true)? }.ok_or(Error::NotAvailable)?;
        let at = place as u32 - 1;
        let cell = element(m, &table, if column { found } else { at }, if column { at } else { found })?;
        m.value(&cell)
    })
}

pub(super) fn vlookup(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    table_lookup(m, args, true)
}
pub(super) fn hlookup(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    table_lookup(m, args, false)
}

/// A line that lies or stands.
fn vector(m: &mut Machine, arg: &Arg) -> Answer<(Line, bool)> {
    let (rows, columns) = size(m, arg)?;
    if rows > 1 && columns > 1 {
        return Err(Error::NotAvailable.into());
    }
    let column = columns == 1;
    Ok((line(m, arg, 0, column)?, column))
}

pub(super) fn match_(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (search, _) = vector(m, &args[1])?;
    let kind = number_of(m, args.get(2), if args.len() > 2 { 0.0 } else { 1.0 })?;
    m.each(&args[..1], &mut |m, v| {
        if let Value::Error(error) = &v[0] {
            return Err((*error).into());
        }
        let wanted = if v[0].is_empty() { Value::Number(0.0) } else { v[0].clone() };
        let found = if kind == 0.0 { search.exact(m, &wanted, true)? } else { search.sorted(m, &wanted, kind < 0.0)? };
        num(found.ok_or(Error::NotAvailable)? as f64 + 1.0)
    })
}

pub(super) fn lookup(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (rows, columns) = size(m, &args[1])?;
    let column = rows >= columns;
    let search = line(m, &args[1], 0, column)?;
    let result = match args.get(2) {
        Some(arg) => {
            let (rows, columns) = size(m, arg)?;
            if rows > 1 && columns > 1 {
                return Err(Error::NotAvailable.into());
            }
            (arg.clone(), columns == 1 && (rows > 1 || column), 0)
        }
        None => (args[1].clone(), column, if column { columns - 1 } else { rows - 1 }),
    };
    m.each(&args[..1], &mut |m, v| {
        if let Value::Error(error) = &v[0] {
            return Err((*error).into());
        }
        let wanted = if v[0].is_empty() { Value::Number(0.0) } else { v[0].clone() };
        let found = search.sorted(m, &wanted, false)?.ok_or(Error::NotAvailable)?;
        let cell = if result.1 { element(m, &result.0, found, result.2)? } else { element(m, &result.0, result.2, found)? };
        m.value(&cell)
    })
}

fn near(kind: f64) -> Answer<Near> {
    Ok(match kind as i32 {
        0 => Near::No,
        -1 => Near::Smaller,
        1 => Near::Larger,
        2 => Near::Pattern,
        _ => return Err(Error::Value.into()),
    })
}

/// The order of the search: only from the end or from the beginning matters here.
fn from_end(kind: f64) -> Answer<bool> {
    match kind as i32 {
        1 | 2 => Ok(false),
        -1 | -2 => Ok(true),
        _ => Err(Error::Value.into()),
    }
}

pub(super) fn xmatch(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (search, _) = vector(m, &args[1])?;
    let how = near(number_of(m, args.get(2), 0.0)?)?;
    let last = from_end(number_of(m, args.get(3), 1.0)?)?;
    m.each(&args[..1], &mut |m, v| {
        if let Value::Error(error) = &v[0] {
            return Err((*error).into());
        }
        num(search.best(m, &v[0], how, last)?.ok_or(Error::NotAvailable)? as f64 + 1.0)
    })
}

pub(super) fn xlookup(m: &mut Machine, args: &[Expr]) -> Answer<Arg> {
    let before = core::mem::replace(&mut m.array, false);
    let result = xlookup_with(m, args, before);
    m.array = before;
    result
}

fn xlookup_with(m: &mut Machine, args: &[Expr], array: bool) -> Answer<Arg> {
    m.array = array;
    let wanted = m.evaluate(&args[0])?;
    m.array = true;
    let (list, results) = (m.evaluate(&args[1])?, m.evaluate(&args[2])?);
    let option = |m: &mut Machine, at: usize, other: f64| match args.get(at) {
        Some(tree) => m.evaluate(tree).and_then(|arg| number_of(m, Some(&arg), other)),
        None => Ok(other),
    };
    let how = near(option(m, 4, 0.0)?)?;
    let last = from_end(option(m, 5, 1.0)?)?;
    m.array = array;
    let (search, column) = vector(m, &list)?;
    let (rows, columns) = size(m, &results)?;
    if search.len() != if column { rows } else { columns } {
        return Err(Error::Value.into());
    }
    let many = matches!(&wanted, Arg::Many(_)) || array && matches!(&wanted, Arg::Area(_, a) if a.first != a.last);
    if many {
        return m.each(&[wanted], &mut |m, v| match search.best(m, &v[0], how, last)? {
            Some(found) => {
                let cell = if column { element(m, &results, found, 0)? } else { element(m, &results, 0, found)? };
                m.value(&cell)
            }
            None => match args.get(3) {
                None | Some(Expr::Missing) => Err(Error::NotAvailable.into()),
                Some(tree) => m.evaluate(tree).and_then(|arg| m.value(&arg)),
            },
        });
    }
    let value = m.value(&wanted)?;
    if let Value::Error(error) = value {
        return Err(error.into());
    }
    match search.best(m, &value, how, last)? {
        // A whole row of the results, as far as they have several columns
        Some(found) => match &results {
            Arg::Area(id, area) => {
                let mut part = *area;
                if column {
                    part.first.row += found;
                    part.last.row = part.first.row;
                } else {
                    part.first.column += found;
                    part.last.column = part.first.column;
                }
                Ok(Arg::Area(*id, part))
            }
            _ => {
                let array = m.array(&results)?;
                let values: Vec<Value> = if column { (0..array.columns).map(|c| array.get(found, c).clone()).collect() } else { (0..array.rows).map(|r| array.get(r, found).clone()).collect() };
                let count = values.len() as u32;
                Ok(Arg::Many(if column { Array::new(1, count, values) } else { Array::new(count, 1, values) }.into()))
            }
        },
        None => match args.get(3) {
            None | Some(Expr::Missing) => Err(Error::NotAvailable.into()),
            Some(tree) => m.evaluate(tree),
        },
    }
}

pub(super) fn index(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let mut table = args[0].clone();
    let which = number_of(m, args.get(3), 1.0)?;
    if let Arg::Areas(list) = &table {
        let (id, area) = *list.get((which as usize).wrapping_sub(1)).ok_or(Error::Ref)?;
        table = Arg::Area(id, area);
    } else if which != 1.0 {
        return Err(Error::Ref.into());
    }
    let (rows, columns) = size(m, &table)?;
    let (mut row, mut column) = (libm::trunc(number_of(m, args.get(1), 0.0)?), libm::trunc(number_of(m, args.get(2), 0.0)?));
    // One number is enough for a single row
    if args.len() == 2 && rows == 1 && columns > 1 {
        (row, column) = (1.0, row);
    }
    if row < 0.0 || column < 0.0 {
        return Err(Error::Value.into());
    }
    if row > rows as f64 || column > columns as f64 {
        return Err(Error::Ref.into());
    }
    let (row, column) = (row as u32, column as u32);
    // 0 means all of them
    let (top, bottom) = if row == 0 { (0, rows - 1) } else { (row - 1, row - 1) };
    let (left, right) = if column == 0 { (0, columns - 1) } else { (column - 1, column - 1) };
    match &table {
        Arg::Area(id, area) => Ok(Arg::Area(*id, Area { first: At::new(area.first.row + top, area.first.column + left), last: At::new(area.first.row + bottom, area.first.column + right) })),
        _ => {
            let array = m.array(&table)?;
            let bottom = bottom.min(array.kept().max(top + 1) - 1);
            let mut values = Vec::new();
            for r in top..=bottom {
                values.extend((left..=right).map(|c| array.get(r, c).clone()));
            }
            Ok(Arg::Many(Array::new(bottom - top + 1, right - left + 1, values).into()))
        }
    }
}

pub(super) fn choose(m: &mut Machine, args: &[Expr]) -> Answer<Arg> {
    let which = m.evaluate(&args[0])?;
    let which = m.value(&which).and_then(|v| m.number(&v))?;
    if which < 1.0 || which >= args.len() as f64 {
        return Err(Error::Value.into());
    }
    m.evaluate(&args[which as usize])
}

pub(super) fn offset(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (id, area) = m.reference(&args[0])?;
    let (rows, columns) = (libm::trunc(number_of(m, args.get(1), 0.0)?), libm::trunc(number_of(m, args.get(2), 0.0)?));
    let height = libm::trunc(number_of(m, args.get(3), area.rows() as f64)?);
    let width = libm::trunc(number_of(m, args.get(4), area.columns() as f64)?);
    let span = |start: f64, size: f64, limit: u32| -> Option<(u32, u32)> {
        let (first, last) = if size < 0.0 { (start + size + 1.0, start) } else { (start, start + size - 1.0) };
        (size != 0.0 && first >= 0.0 && last < limit as f64).then_some((first as u32, last as u32))
    };
    let (top, bottom) = span(area.first.row as f64 + rows, height, ROWS).ok_or(Error::Ref)?;
    let (left, right) = span(area.first.column as f64 + columns, width, COLUMNS).ok_or(Error::Ref)?;
    Ok(Arg::Area(id, Area { first: At::new(top, left), last: At::new(bottom, right) }))
}

pub(super) fn indirect(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let value = m.value(&args[0])?;
    let text = m.text(&value)?;
    // The other way to write references, R1C1, is not read
    if number_of(m, args.get(1), 1.0)? == 0.0 {
        return Err(Error::Ref.into());
    }
    let grammar = crate::Grammar::of_language(m.book.locale.language);
    let formula = formula::read(m.book, m.place.0, text.trim(), grammar).map_err(|_| Error::Ref)?;
    let tree = formula.tree().ok_or(Error::Ref)?;
    match m.evaluate(tree).map_err(|fail| if fail == Fail::Error(Error::Name) { Fail::Error(Error::Ref) } else { fail })? {
        arg @ (Arg::Area(..) | Arg::Areas(_)) => Ok(arg),
        _ => Err(Error::Ref.into()),
    }
}

fn own_or(m: &mut Machine, args: &[Arg]) -> Answer<Area> {
    match args.first() {
        None | Some(Arg::Missing) => Ok(Area::cell(m.place.1)),
        Some(arg) => m.reference(arg).map(|r| r.1),
    }
}

pub(super) fn row(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let area = own_or(m, args)?;
    if m.array && area.rows() > 1 {
        let area = if area.rows() > 1_000_000 { m.reference(&args[0]).and_then(|(id, a)| m.filled(id, a))? } else { area };
        let values = (area.first.row..=area.last.row).map(|r| Value::Number(r as f64 + 1.0)).collect();
        return Ok(Arg::Many(Array::new(area.rows(), 1, values).into()));
    }
    of(num(area.first.row as f64 + 1.0))
}

pub(super) fn column(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let area = own_or(m, args)?;
    if m.array && area.columns() > 1 {
        let values = (area.first.column..=area.last.column).map(|c| Value::Number(c as f64 + 1.0)).collect();
        return Ok(Arg::Many(Array::new(1, area.columns(), values).into()));
    }
    of(num(area.first.column as f64 + 1.0))
}

pub(super) fn rows(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let size = size(m, &args[0])?;
    of(num(size.0 as f64))
}
pub(super) fn columns(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let size = size(m, &args[0])?;
    of(num(size.1 as f64))
}

pub(super) fn areas(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    match &args[0] {
        Arg::Areas(list) => of(num(list.len() as f64)),
        arg => m.reference(arg).and_then(|_| of(num(1.0))),
    }
}

pub(super) fn address(m: &mut Machine, v: &[Value]) -> Answer {
    let (row, column) = (libm::trunc(m.number(&v[0])?), libm::trunc(m.number(&v[1])?));
    let part = |at: usize| match v.get(at) {
        None | Some(Value::Empty) => Ok(1.0),
        Some(v) => m.number(v),
    };
    let (kind, usual) = (part(2)?, part(3)? != 0.0);
    if !(1.0..=ROWS as f64).contains(&row) || !(1.0..=COLUMNS as f64).contains(&column) || !(1.0..5.0).contains(&kind) {
        return Err(Error::Value.into());
    }
    let (fixed_row, fixed_column) = (matches!(kind as i32, 1 | 2), matches!(kind as i32, 1 | 3));
    let mut text = String::new();
    if let Some(sheet) = v.get(4) {
        let name = m.text(sheet)?;
        if name.contains(|c: char| !c.is_alphanumeric() && c != '_') || name.starts_with(|c: char| c.is_ascii_digit()) {
            text = alloc::format!("'{}'!", name.replace('\'', "''"));
        } else {
            text = alloc::format!("{name}!");
        }
    }
    if usual {
        crate::place::Point { at: At::new(row as u32 - 1, column as u32 - 1), fixed_row, fixed_column }.write(&mut text);
    } else {
        let part = |letter: char, number: f64, fixed: bool| if fixed { alloc::format!("{letter}{number}") } else { alloc::format!("{letter}[{number}]") };
        text += &part('R', row, fixed_row);
        text += &part('C', column, fixed_column);
    }
    Ok(Value::text(&text))
}

pub(super) fn sheet(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let place = |m: &Machine, id: SheetId| m.book.sheets().iter().position(|s| s.id() == id);
    let at = match args.first() {
        None => place(m, m.place.0),
        Some(Arg::Area(id, _)) => place(m, *id),
        Some(arg) => {
            let value = m.value(arg)?;
            let name: Arc<str> = m.text(&value)?;
            m.book.sheets().iter().position(|s| crate::workbook::same_name(s.name(), &name))
        }
    };
    of(num(at.ok_or(Error::NotAvailable)? as f64 + 1.0))
}

pub(super) fn sheets(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    if let Some(arg) = args.first() {
        m.reference(arg)?;
        return of(num(1.0));
    }
    of(num(m.book.sheets().len() as f64))
}

pub(super) fn filter(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (table, wanted) = (m.array(&args[0])?, m.array(&args[1])?);
    let by_row = wanted.columns == 1 && wanted.rows == table.rows;
    if !by_row && !(wanted.rows == 1 && wanted.columns == table.columns) {
        return Err(Error::Value.into());
    }
    let table = if by_row { table } else { table.turned() };
    let mut values = Vec::new();
    for row in 0..table.kept() {
        let chosen = if by_row { wanted.get(row, 0) } else { wanted.get(0, row) };
        if m.truth(chosen)? {
            values.extend((0..table.columns).map(|c| table.get(row, c).clone()));
        }
    }
    if values.is_empty() {
        // Excel says #CALC!, which older programs do not know
        return args.get(2).cloned().ok_or(Fail::Error(Error::Value));
    }
    let result = Array::new(values.len() as u32 / table.columns, table.columns, values);
    Ok(Arg::Many(if by_row { result } else { result.turned() }.into()))
}

fn give(table: &Array, rows: &[u32], turned: bool) -> Answer<Arg> {
    let values = rows.iter().flat_map(|r| (0..table.columns).map(move |c| table.get(*r, c).clone())).collect();
    let result = Array::new(rows.len() as u32, table.columns, values);
    Ok(Arg::Many(if turned { result.turned() } else { result }.into()))
}

pub(super) fn sort(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let (by, order) = (number_of(m, args.get(1), 1.0)?, number_of(m, args.get(2), 1.0)?);
    let turned = match args.get(3) {
        None | Some(Arg::Missing) => false,
        Some(arg) => m.value(arg).and_then(|v| m.truth(&v))?,
    };
    let table = m.array(&args[0])?;
    let table = if turned { table.turned() } else { table };
    if by < 1.0 || by > table.columns as f64 || order != 1.0 && order != -1.0 {
        return Err(Error::Value.into());
    }
    let mut rows: Vec<u32> = (0..table.kept()).collect();
    let key = |r: &u32| table.get(*r, by as u32 - 1);
    rows.sort_by(|a, b| super::sort_order(key(a), key(b), order < 0.0));
    give(&table, &rows, turned)
}

pub(super) fn unique(m: &mut Machine, args: &[Arg]) -> Answer<Arg> {
    let mut flag = |at: usize| match args.get(at) {
        None | Some(Arg::Missing) => Ok(false),
        Some(arg) => m.value(arg).and_then(|v| m.truth(&v)),
    };
    let (turned, once) = (flag(1)?, flag(2)?);
    let table = m.array(&args[0])?;
    let table = if turned { table.turned() } else { table };
    let mut seen: BTreeMap<Vec<Option<Key>>, (u32, u32)> = BTreeMap::new();
    for row in 0..table.kept() {
        let key = (0..table.columns).map(|c| Key::of(table.get(row, c))).collect();
        seen.entry(key).or_insert((row, 0)).1 += 1;
    }
    let mut rows: Vec<u32> = seen.values().filter(|(_, count)| !once || *count == 1).map(|(row, _)| *row).collect();
    if rows.is_empty() {
        return Err(Error::Value.into());
    }
    rows.sort_unstable();
    give(&table, &rows, turned)
}
