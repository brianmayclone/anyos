//! References that follow their cells when rows, columns or cells move.
use super::{Body, Expr, Formula};
use crate::{place::{Area, At, Point, COLUMNS, ROWS}, sheet::SheetId, value::Error};

/// Something that moves cells.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Move {
    /// Rows (or columns) from this one on go down (or right) by a number, or up if it is
    /// negative: then so many are taken away, beginning with the first
    Lines { sheet: SheetId, rows: bool, first: u32, by: i64 },
    /// An area goes to another place, also of another sheet
    Cells { from: SheetId, area: Area, to: SheetId, at: At },
    /// A sheet goes away
    Sheet(SheetId),
}

/// Where a line and its end go. `None` when nothing is left.
fn line(first: u32, last: u32, start: u32, by: i64, limit: u32) -> Option<(u32, u32)> {
    if by >= 0 {
        let moved = |n: u32| if n >= start { n as i64 + by } else { n as i64 };
        let (first, last) = (moved(first), moved(last));
        return (first < limit as i64).then(|| (first as u32, last.min(limit as i64 - 1) as u32));
    }
    let end = start as i64 - by;
    let (first, last) = (first as i64, last as i64);
    if first >= start as i64 && last < end {
        return None;
    }
    let new_first = if first >= end { first + by } else { first.min(start as i64) };
    let new_last = if last >= end { last + by } else if last >= start as i64 { start as i64 - 1 } else { last };
    Some((new_first as u32, new_last as u32))
}

impl Move {
    /// Where an area is afterwards. `None` when it is gone.
    pub fn area(&self, sheet: SheetId, area: Area) -> Option<(SheetId, Area)> {
        match *self {
            Move::Lines { sheet: changed, rows, first, by } if changed == sheet => {
                if rows {
                    if area.whole_columns() {
                        return Some((sheet, area));
                    }
                    let (top, bottom) = line(area.first.row, area.last.row, first, by, ROWS)?;
                    Some((sheet, Area { first: At::new(top, area.first.column), last: At::new(bottom, area.last.column) }))
                } else {
                    if area.whole_rows() {
                        return Some((sheet, area));
                    }
                    let (left, right) = line(area.first.column, area.last.column, first, by, COLUMNS)?;
                    Some((sheet, Area { first: At::new(area.first.row, left), last: At::new(area.last.row, right) }))
                }
            }
            Move::Cells { from, area: moved, to, at } => {
                if from == sheet && moved.covers(&area) {
                    let (rows, columns) = (at.row as i64 - moved.first.row as i64, at.column as i64 - moved.first.column as i64);
                    return Some((to, Area { first: area.first.moved(rows, columns)?, last: area.last.moved(rows, columns)? }));
                }
                Some((sheet, area))
            }
            Move::Sheet(gone) if gone == sheet => None,
            _ => Some((sheet, area)),
        }
    }

    /// Changes the references of a formula. `own`: its sheet before, `new`: its sheet
    /// afterwards. Tells whether something changed.
    pub fn apply(&self, formula: &mut Formula, own: SheetId, new: SheetId) -> bool {
        let Body::Tree(tree) = &mut formula.body else { return false };
        let mut changed = false;
        tree.each_mut(&mut |part| {
            let Some((sheet, area)) = (if matches!(part, Expr::Paren(_)) { None } else { part.area() }) else {
                if let Expr::Name(sheet @ Some(_), _) = part {
                    if matches!(self, Move::Sheet(gone) if *sheet == Some(*gone)) {
                        *part = Expr::Error(Error::Ref);
                        changed = true;
                    }
                }
                return false;
            };
            let named = sheet.unwrap_or(own);
            let Some((to, moved)) = self.area(named, area) else {
                *part = Expr::Error(Error::Ref);
                changed = true;
                return true;
            };
            if (to, moved) == (named, area) && own == new {
                return true;
            }
            // Written without a sheet as long as it is the own one
            let to = if to == new && (sheet.is_none() || to != named) { None } else { Some(to) };
            // The corners keep their order and their signs
            let corner = |point: Point, other: Option<Point>| {
                let pick = |is_first: bool, first: u32, last: u32| if is_first { first } else { last };
                Point {
                    at: At::new(
                        pick(other.is_none_or(|o| point.at.row <= o.at.row), moved.first.row, moved.last.row),
                        pick(other.is_none_or(|o| point.at.column <= o.at.column), moved.first.column, moved.last.column),
                    ),
                    ..point
                }
            };
            // Equal corners would both become the first
            let second = |one: Point, other: Point| {
                let mut point = corner(other, Some(one));
                if one.at.row == other.at.row {
                    point.at.row = moved.last.row;
                }
                if one.at.column == other.at.column {
                    point.at.column = moved.last.column;
                }
                point
            };
            let new_part = match part {
                Expr::Cell(_, point) => Expr::Cell(to, corner(*point, None)),
                Expr::Area(_, one, other) => Expr::Area(to, corner(*one, Some(*other)), second(*one, *other)),
                Expr::Columns(_, one, other) => Expr::Columns(to, Point { at: At::new(one.at.row, corner(*one, Some(*other)).at.column), ..*one }, Point { at: At::new(other.at.row, second(*one, *other).at.column), ..*other }),
                Expr::Rows(_, one, other) => Expr::Rows(to, Point { at: At::new(corner(*one, Some(*other)).at.row, one.at.column), ..*one }, Point { at: At::new(second(*one, *other).at.row, other.at.column), ..*other }),
                _ => return false,
            };
            changed |= *part != new_part;
            *part = new_part;
            true
        });
        changed
    }
}
