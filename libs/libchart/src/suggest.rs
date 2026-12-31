//! Makes a chart of selected cells.
use alloc::{string::String, vec::Vec};
use libsheet::{chart::{Axis, Chart, Corner, Kind, Legend, Series, Stack, Title}, formula::Expr, place::Point, Area, At, Formula, Sheet, Value, Workbook};

/// More series than this are nothing to look at.
const MOST: u32 = 30;

/// Words in the first row and column become names. The longer side of the numbers is that
/// of the places. `None` when there are no numbers.
pub fn suggest(book: &Workbook, sheet: &Sheet, area: Area, kind: Kind, place: (Corner, Corner)) -> Option<Chart> {
    let area = sheet.used()?.common(&area)?;
    let (f, l) = (area.first, area.last);
    let number = |at: At| matches!(sheet.value(at), Value::Number(_));
    let date = |at: At| number(at) && libnumfmt::code::is_date(&book.styles.get(sheet.style(at)).format);
    let word = |at: At| matches!(sheet.value(at), Value::Text(_)) || date(at);
    let scatter = matches!(kind, Kind::Scatter { .. });
    // Names: words and dates beside numbers, or an empty corner
    let any = |mut cells: &mut dyn Iterator<Item = At>, is: &dyn Fn(At) -> bool| Iterator::any(&mut cells, is);
    let row_cells = |row: u32| (f.column..=l.column).map(move |c| At::new(row, c));
    let column_cells = |column: u32| (f.row..=l.row).map(move |r| At::new(r, column));
    let titles = f.row < l.row && any(&mut row_cells(f.row).skip((f.column < l.column) as usize), &word) && !any(&mut row_cells(f.row).skip(1), &|at| number(at) && !date(at));
    let from_row = f.row + titles as u32;
    let below = || column_cells(f.column).skip(titles as usize);
    let names = f.column < l.column && any(&mut below(), &word) && !any(&mut below(), &|at| number(at) && !date(at));
    // A corner without words belongs to years above and beside the numbers
    let corner = sheet.value(f).is_empty() && f.row < l.row && f.column < l.column;
    let (titles, names) = (titles || corner, names || corner);
    let from_row = from_row.max(f.row + titles as u32);
    let from_column = f.column + names as u32;
    let body = Area { first: At::new(from_row, from_column), last: l };
    if from_row > l.row || from_column > l.column || !sheet.cells(body).any(|c| matches!(c.1.value, Value::Number(_))) {
        return None;
    }
    let by_column = body.rows() >= body.columns() || scatter;

    let point = |at: At| Point { at, fixed_row: true, fixed_column: true };
    let cells = |a: Area| Formula::new(if a.count() == 1 { Expr::Cell(Some(sheet.id()), point(a.first)) } else { Expr::Area(Some(sheet.id()), point(a.first), point(a.last)) });
    // The strip of numbers, the strip of names and the cell with the title
    let strip = |n: u32| if by_column { Area::new(At::new(from_row, n), At::new(l.row, n)) } else { Area::new(At::new(n, from_column), At::new(n, l.column)) };
    let (mut first, last) = if by_column { (from_column, l.column) } else { (from_row, l.row) };
    let mut categories = match (by_column, names, titles) {
        (true, true, _) => Some(cells(strip(f.column))),
        (false, _, true) => Some(cells(strip(f.row))),
        _ => None,
    };
    if scatter && !names && first < last {
        categories = Some(cells(strip(first)));
        first += 1;
    }
    let has_title = if by_column { titles } else { names };
    let title = |n: u32| At::new(if by_column { f.row } else { n }, if by_column { n } else { f.column });
    let list: Vec<u32> = (first..=last).filter(|&n| sheet.cells(strip(n)).any(|c| matches!(c.1.value, Value::Number(_)))).take(MOST as usize).collect();
    let series: Vec<Series> = list
        .iter()
        .map(|&n| Series { name: has_title.then(|| Title::Cell(cells(Area::cell(title(n))))), values: cells(strip(n)), categories: categories.clone(), colour: None })
        .collect();
    let one = series.len() == 1;
    let pie = matches!(kind, Kind::Pie | Kind::Ring);
    Some(Chart {
        name: String::new(),
        first: place.0,
        last: place.1,
        kind,
        stack: Stack::Beside,
        title: if one || pie { series.first().and_then(|s| s.name.clone()) } else { None },
        legend: if pie { Legend::Right } else if one { Legend::None } else { Legend::Bottom },
        series,
        across: Axis::default(),
        up: Axis { grid: true, ..Axis::default() },
        labels: pie,
        kept: None,
    })
}
