//! The pointer on the cells and headings: select, pull edges and the fill handle, and
//! give cells to a formula.
use crate::{app, board, charts, changed, moved, pictures, ui, writing};
use libsheet::{place::{COLUMNS, ROWS}, Area, At};
use libsheetview::{Box2, Grip, Hit};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    None,
    Cells,
    Columns(u32),
    Rows(u32),
    /// The column, where the pointer began, and how wide it was
    ColumnEdge(u32, i32, i32),
    RowEdge(u32, i32, i32),
    Fill,
    /// A chart: where it was caught, by the pointer at which place, and where it lay
    Chart(Grip, (i32, i32), Box2),
    Picture(Grip, (i32, i32), Box2),
    /// Cells for the formula that is typed
    Pick,
}

/// The place of the pointer in pixels, for scrolling at the edge.
static mut LAST: (i32, i32) = (0, 0);
/// Time and place of the last click.
static mut CLICK: (u32, i32, i32) = (0, 0, 0);

pub fn connect() {
    let canvas = &app().board.canvas;
    canvas.on_mouse_down(down);
    canvas.on_mouse_move(drag);
    canvas.on_mouse_up(|_, _, _| up());
    crate::menu::attach_context(canvas);
}

fn is_double(x: i32, y: i32) -> bool {
    let now = anyos_std::sys::uptime_ms();
    let last = unsafe { CLICK };
    let double = now.wrapping_sub(last.0) < 450 && (x - last.1).abs() < 5 && (y - last.2).abs() < 5;
    unsafe { CLICK = (if double { 0 } else { now }, x, y) };
    double
}

fn down(x: i32, y: i32, button: u32) {
    let a = app();
    if button > 2 {
        return;
    }
    let double = button == 1 && is_double(x, y);
    let (x, y) = (a.board.pixels(x), a.board.pixels(y));
    let modifiers = ui::get_modifiers();
    let (shift, ctrl) = (modifiers & ui::MOD_SHIFT != 0, modifiers & ui::MOD_CTRL != 0);
    let single = a.board.selection.areas.len() == 1;
    let hit = a.board.view.hit(x, y, single.then(|| a.board.selection.last()));

    if button == 1 && a.writing.is_some() {
        writing::read_cursor();
        if writing::wants_cell() {
            match hit {
                Hit::Cell(at) => {
                    a.drag = Drag::Pick;
                    return writing::pick(at, shift);
                }
                Hit::Column(c) => return writing::pick_area(Area::new(At::new(0, c), At::new(ROWS - 1, c)), At::new(0, c), At::new(0, c)),
                Hit::Row(r) => return writing::pick_area(Area::new(At::new(r, 0), At::new(r, COLUMNS - 1)), At::new(r, 0), At::new(r, 0)),
                _ => {}
            }
        }
    }
    if !writing::finish() {
        return;
    }
    a.board.home = None;
    unsafe { LAST = (x, y) };
    if button == 1 && crate::filters::down(x, y) || charts::down(x, y, button) || pictures::down(x, y, button) {
        return;
    }
    let sheet = a.doc.book().sheet(a.sheet).expect("shown");
    if button == 2 {
        // The menu belongs to what is selected, or to what was clicked
        let inside = |at: At| a.board.selection.areas.iter().any(|s| s.contains(at));
        match hit {
            Hit::Cell(at) if !inside(at) => a.board.selection.go(sheet, at),
            Hit::Column(c) | Hit::ColumnEdge(c) if !a.areas().iter().any(|s| s.whole_columns() && s.contains(At::new(0, c))) => a.board.selection.lines(true, c, c, false),
            Hit::Row(r) | Hit::RowEdge(r) if !a.areas().iter().any(|s| s.whole_rows() && s.contains(At::new(r, 0))) => a.board.selection.lines(false, r, r, false),
            _ => {}
        }
        return moved();
    }
    match hit {
        Hit::All => a.board.selection = libsheetview::Selection::area(Area::all()),
        Hit::Column(c) => {
            let from = if shift { a.active().column } else { c };
            a.board.selection.lines(true, from, c, ctrl);
            a.drag = Drag::Columns(from);
        }
        Hit::Row(r) => {
            let from = if shift { a.active().row } else { r };
            a.board.selection.lines(false, from, r, ctrl);
            a.drag = Drag::Rows(from);
        }
        Hit::ColumnEdge(c) if double => {
            let (first, last) = lines(true, c);
            for column in first..=last.min(first + 500) {
                let width = board::fitting(column);
                app().doc.set_widths(a.sheet, column, column, width);
            }
            return changed();
        }
        Hit::RowEdge(r) if double => {
            let (first, last) = lines(false, r);
            a.doc.set_heights(a.sheet, first, last, None);
            return changed();
        }
        Hit::ColumnEdge(c) => a.drag = Drag::ColumnEdge(c, x, a.board.view.across.size(c)),
        Hit::RowEdge(r) => a.drag = Drag::RowEdge(r, y, a.board.view.down.size(r)),
        Hit::Handle => {
            a.board.filling = Some(a.board.selection.last());
            a.drag = Drag::Fill;
        }
        Hit::Cell(at) => {
            if double {
                return writing::begin(None, false);
            }
            if shift {
                a.board.selection.stretch(sheet, at);
            } else if ctrl {
                a.board.selection.add(sheet, at);
            } else {
                a.board.selection.go(sheet, at);
            }
            a.drag = Drag::Cells;
        }
    }
    unsafe { LAST = (x, y) };
    moved();
}

/// All selected columns or rows if this one is among them.
fn lines(columns: bool, index: u32) -> (u32, u32) {
    let a = app();
    let found = a.areas().iter().find(|s| if columns { s.whole_columns() && s.contains(At::new(0, index)) } else { s.whole_rows() && s.contains(At::new(index, 0)) });
    found.map_or((index, index), |s| if columns { (s.first.column, s.last.column) } else { (s.first.row, s.last.row) })
}

fn drag(x: i32, y: i32) {
    let a = app();
    if a.drag == Drag::None {
        return;
    }
    let (x, y) = (a.board.pixels(x), a.board.pixels(y));
    unsafe { LAST = (x, y) };
    follow(x, y);
}

fn follow(x: i32, y: i32) {
    let a = app();
    let at = a.board.view.cell_at(x, y);
    let sheet = a.doc.book().sheet(a.sheet).expect("shown");
    match a.drag {
        Drag::None => {}
        Drag::Cells => {
            if a.board.selection.moving() != at {
                a.board.selection.stretch(sheet, at);
                moved();
            }
        }
        Drag::Columns(from) | Drag::Rows(from) => {
            let columns = matches!(a.drag, Drag::Columns(_));
            a.board.selection.areas.pop();
            a.board.selection.lines(columns, from, if columns { at.column } else { at.row }, true);
            moved();
        }
        Drag::ColumnEdge(column, start, size) => {
            let left = a.board.view.place(Area::cell(At::new(0, column))).left;
            a.board.guide = Some((true, left + (size + x - start).max(0)));
            a.board.dirty = true;
        }
        Drag::RowEdge(row, start, size) => {
            let top = a.board.view.place(Area::cell(At::new(row, 0))).top;
            a.board.guide = Some((false, top + (size + y - start).max(0)));
            a.board.dirty = true;
        }
        Drag::Fill => {
            let to = Some(filled(a.board.selection.last(), at));
            if a.board.filling != to {
                a.board.filling = to;
                a.board.dirty = true;
            }
        }
        Drag::Pick => writing::pick(at, true),
        Drag::Chart(grip, from, b) => charts::follow(grip, from, b, x, y),
        Drag::Picture(grip, from, b) => pictures::follow(grip, from, b, x, y),
    }
}

/// The handle fills in one direction, the one in which the pointer went further.
fn filled(from: Area, to: At) -> Area {
    let beyond = |first: u32, last: u32, at: u32| if at > last { at - last } else { first.saturating_sub(at) };
    let down = beyond(from.first.row, from.last.row, to.row);
    let across = beyond(from.first.column, from.last.column, to.column);
    if down == 0 && across == 0 {
        return from;
    }
    if down >= across {
        from.with(&Area::new(At::new(to.row, from.first.column), At::new(to.row, from.last.column)))
    } else {
        from.with(&Area::new(At::new(from.first.row, to.column), At::new(from.last.row, to.column)))
    }
}

fn up() {
    let a = app();
    let drag = core::mem::replace(&mut a.drag, Drag::None);
    let (x, y) = unsafe { LAST };
    match drag {
        Drag::ColumnEdge(column, start, size) if x != start && a.board.guide.is_some() => {
            let width = a.board.view.emu(size + x - start);
            let (first, last) = lines(true, column);
            if width == 0 {
                a.doc.hide_columns(a.sheet, first, last, true);
            } else {
                if size == 0 {
                    a.doc.hide_columns(a.sheet, first, last, false);
                }
                a.doc.set_widths(a.sheet, first, last, Some(width));
            }
            changed();
        }
        Drag::RowEdge(row, start, size) if y != start && a.board.guide.is_some() => {
            let height = a.board.view.emu(size + y - start);
            let (first, last) = lines(false, row);
            if height == 0 {
                a.doc.hide_rows(a.sheet, first, last, true);
            } else {
                if size == 0 {
                    a.doc.hide_rows(a.sheet, first, last, false);
                }
                a.doc.set_heights(a.sheet, first, last, Some(height));
            }
            changed();
        }
        Drag::Chart(grip, from, b) => charts::up(grip, from, b, x, y),
        Drag::Picture(grip, from, b) => pictures::up(grip, from, b, x, y),
        Drag::Fill => {
            let from = a.board.selection.last();
            if let Some(to) = a.board.filling.filter(|to| *to != from) {
                a.doc.fill(a.sheet, from, to);
                a.board.selection = libsheetview::Selection::area(to);
                changed();
            }
        }
        _ => {}
    }
    a.board.guide = None;
    a.board.filling = None;
    if drag != Drag::None {
        a.board.dirty = true;
    }
}

/// Scrolls while the pointer is held beside the cells.
pub fn pull() {
    let a = app();
    if !matches!(a.drag, Drag::Cells | Drag::Columns(_) | Drag::Rows(_) | Drag::Fill | Drag::Pick) {
        return;
    }
    let (x, y) = unsafe { LAST };
    let (left, top) = a.board.view.frozen_end();
    let (right, bottom) = a.board.view.size;
    let by = |place: i32, first: i32, last: i32| if place >= last { (place - last + 8).min(60) as i64 } else if place < first { (place - first - 8).max(-60) as i64 } else { 0 };
    let across = if matches!(a.drag, Drag::Rows(_)) { 0 } else { by(x, left, right) };
    let down = if matches!(a.drag, Drag::Columns(_)) { 0 } else { by(y, top, bottom) };
    // Frozen cells can be selected too, so only what is beside everything counts there
    let across = if across < 0 && x >= a.board.view.head.0 && a.board.view.frozen.1 > 0 { 0 } else { across };
    let down = if down < 0 && y >= a.board.view.head.1 && a.board.view.frozen.0 > 0 { 0 } else { down };
    if (across, down) != (0, 0) {
        let scroll = a.board.view.scroll;
        a.board.scroll_to((scroll.0 + across, scroll.1 + down));
        follow(x, y);
    }
}
