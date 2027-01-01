//! What the menus, buttons and keys do.
use crate::{app, board, changed, charts, clip, files, filters, finding, menu::*, moved, pictures, pivots, printing, question, rules, tabs, ui, writing};
use anyos_std::i18n::t;
use libsheet::{edit::Clear, formula::Words, place::{COLUMNS, ROWS}, style::Underline, Area, At, Style, Value};
use libsheetview::Selection;

pub fn run(id: u32) {
    let a = app();
    // What is typed belongs to the cell before anything else happens
    if !writing::finish() {
        return;
    }
    let area = a.board.selection.last();
    let sheet = a.sheet;
    match id {
        // The window belongs to one table of a document
        NEW | OPEN | SAVE_AS if a.file.embedded.is_some() => return,
        NEW => return files::new(),
        OPEN => return files::choose(),
        SAVE => return files::save(),
        SAVE_AS => return files::save_as(),
        QUIT => return files::unless_unsaved(ui::quit),
        UNDO => return step_back(true),
        REDO => return step_back(false),
        CUT => return clip::take(true),
        COPY => return clip::take(false),
        PASTE => return clip::paste(false),
        PASTE_VALUES => return clip::paste(true),
        CLEAR if a.board.chart.is_some() => charts::delete(),
        CLEAR if a.board.picture.is_some() => pictures::delete(),
        PICTURE => pictures::insert(),
        CLEAR if a.sheet().pivots.iter().any(|p| a.areas().iter().any(|s| s.covers(&p.area))) => a.doc.together(|doc| {
            pivots::delete_selected(doc);
            doc.clear(sheet, &app().board.selection.areas, Clear::Contents);
        }),
        CLEAR => a.doc.clear(sheet, &a.board.selection.areas, Clear::Contents),
        PIVOT => return pivots::open(),
        REFRESH => return pivots::refresh(),
        CLEAR_LOOKS => a.doc.clear(sheet, &a.board.selection.areas, Clear::Looks),
        SELECT_ALL => {
            a.board.selection = Selection::area(Area::all());
            return moved();
        }
        ADD_ROWS if !area.whole_columns() => refused(a.doc.insert_rows(sheet, area.first.row, area.rows()).is_err()),
        ADD_COLUMNS if !area.whole_rows() => refused(a.doc.insert_columns(sheet, area.first.column, area.columns()).is_err()),
        DELETE_ROWS if !area.whole_columns() => refused(a.doc.delete_rows(sheet, area.first.row, area.rows()).is_err()),
        DELETE_COLUMNS if !area.whole_rows() => refused(a.doc.delete_columns(sheet, area.first.column, area.columns()).is_err()),
        _ if (CHART..CHART + charts::KINDS.len() as u32).contains(&id) => return charts::add(charts::KINDS[(id - CHART) as usize].0),
        FILTER => return filters::toggle(),
        RULES => return rules::open(),
        PRINT => return printing::print(),
        FIND => return finding::open(),
        GRID => a.doc.change_sheet(sheet, area, &mut |s| s.grid = !s.grid),
        FIT_PAGE => a.doc.change_sheet(sheet, area, &mut |s| s.paper.fit = if s.paper.fit.is_some() { None } else { Some((1, 0)) }),
        ADD_SHEET => return tabs::add(),
        SUM => return sum(),
        BOLD => {
            let on = !a.style().font.bold;
            restyle(|s| s.font.bold = on);
        }
        ITALIC => {
            let on = !a.style().font.italic;
            restyle(|s| s.font.italic = on);
        }
        UNDERLINE => {
            let line = if a.style().font.underline == Underline::None { Underline::Single } else { Underline::None };
            restyle(|s| s.font.underline = line);
        }
        STRIKE => {
            let on = !a.style().font.strike;
            restyle(|s| s.font.strike = on);
        }
        WRAP => {
            let on = !a.style().align.wrap;
            restyle(|s| s.align.wrap = on);
        }
        MERGE => return merge(area),
        SPLIT => a.doc.split(sheet, area),
        FIT => {
            let widths: alloc::vec::Vec<_> = (area.first.column..=area.last.column.min(area.first.column + 500)).map(|c| (c, board::fitting(c))).collect();
            a.doc.together(|doc| widths.iter().for_each(|(c, width)| doc.set_widths(sheet, *c, *c, *width)));
        }
        HIDE_ROWS if !area.whole_columns() => a.doc.hide_rows(sheet, area.first.row, area.last.row, true),
        HIDE_COLUMNS if !area.whole_rows() => a.doc.hide_columns(sheet, area.first.column, area.last.column, true),
        SHOW_HIDDEN => show_hidden(area),
        SORT_UP => sort(area, false),
        SORT_DOWN => sort(area, true),
        INSPECTOR => crate::inspector::toggle(),
        FREEZE => {
            let at = a.active();
            let (rows, columns) = if a.sheet().frozen != (0, 0) { (0, 0) } else if at == At::new(0, 0) { (1, 0) } else { (at.row, at.column) };
            a.doc.freeze(sheet, rows, columns);
            a.board.view.scroll = (0, 0);
        }
        ZOOM_IN => return a.board.set_zoom(board::ZOOM.into_iter().find(|&z| z > a.board.zoom).unwrap_or(400)),
        ZOOM_OUT => return a.board.set_zoom(board::ZOOM.into_iter().rev().find(|&z| z < a.board.zoom).unwrap_or(25)),
        ZOOM_FULL => return a.board.set_zoom(100),
        _ => return,
    }
    changed();
}

fn refused(refused: bool) {
    if refused {
        question::complain(t("This is not possible here, because cells that belong together would be cut apart or lost."));
    }
}

pub fn restyle(mut change: impl FnMut(&mut Style)) {
    let a = app();
    a.doc.restyle(a.sheet, &a.board.selection.areas, &mut change);
    changed();
}

fn step_back(undo: bool) {
    let a = app();
    let Some(place) = (if undo { a.doc.undo() } else { a.doc.redo() }) else { return };
    a.board.copied = None;
    // The sheet itself may be the one that went or came
    let sheet = if a.doc.book().sheet(place.sheet).is_some() { place.sheet } else { a.doc.book().sheets()[0].id() };
    if sheet != a.sheet {
        tabs::show(sheet);
    }
    changed();
    a.board.stale = true;
    a.board.selection = Selection::area(place.area);
    a.board.reveal(place.area.first);
}

fn merge(area: Area) {
    let a = app();
    if area.count() < 2 {
        return;
    }
    let filled = a.sheet().cells(area).filter(|(at, c)| *at != area.first && !c.is_blank()).count();
    let run = move || {
        app().doc.merge(app().sheet, area);
        app().board.selection = Selection::area(area);
        changed();
    };
    if filled == 0 {
        return run();
    }
    question::ask(t("Merge these cells?"), t("Only the content of the first cell stays."), &[t("Merge Cells"), t("Cancel")], move |answer| {
        if answer == 0 {
            run();
        }
    });
}

/// Hidden rows and columns inside of the selection, and next to it.
fn show_hidden(area: Area) {
    let a = app();
    let (sheet, view) = (a.sheet, &a.board.view);
    let grown = |axis: &libsheetview::Axis, mut first: u32, mut last: u32, end: u32| {
        while first > 0 && axis.size(first - 1) == 0 {
            first -= 1;
        }
        while last + 1 < end && axis.size(last + 1) == 0 {
            last += 1;
        }
        (first, last)
    };
    let columns = grown(&view.across, area.first.column, area.last.column, COLUMNS);
    let rows = grown(&view.down, area.first.row, area.last.row, ROWS);
    if (columns.0..=columns.1).any(|c| view.across.size(c) == 0) {
        a.doc.hide_columns(sheet, columns.0, columns.1, false);
    }
    // Only rows that exist can be hidden
    if a.sheet().rows().any(|(n, r)| r.hidden && (rows.0..=rows.1).contains(&n)) {
        a.doc.hide_rows(sheet, rows.0, rows.1, false);
    }
}

/// Sorts by the column of the active cell. One cell stands for the table around it.
fn sort(area: Area, down: bool) {
    let a = app();
    let column = a.active().column;
    let single = a.board.selection.is_single(a.sheet());
    let area = if single { around(a.active()) } else { a.sheet().used().and_then(|u| u.common(&area)).unwrap_or(area) };
    if area.rows() < 2 {
        return;
    }
    // Words above numbers are titles
    let text = |row: u32, c: u32| matches!(a.sheet().value(At::new(row, c)), Value::Text(_));
    let titles = single && (area.first.column..=area.last.column).all(|c| text(area.first.row, c)) && (area.first.column..=area.last.column).any(|c| !text(area.first.row + 1, c));
    refused(a.doc.sort(a.sheet, area, &[(column, down)], titles).is_err());
    a.board.selection = Selection::area(area);
}

/// The filled cells without a gap around a cell.
pub fn around(at: At) -> Area {
    let sheet = app().sheet();
    let mut area = Area::cell(at);
    // Every round takes at least one more row or column
    for _ in 0..100_000 {
        let edge = |first: At, last: At| Area::new(first, last);
        let (f, l) = (area.first, area.last);
        let mut next = area;
        let mut look = |strip: Option<Area>| {
            if let Some(strip) = strip.filter(|s| sheet.cells(*s).any(|(_, c)| !c.is_blank())) {
                next = next.with(&strip);
            }
        };
        look(f.row.checked_sub(1).map(|r| edge(At::new(r, f.column), At::new(r, l.column))));
        look((l.row + 1 < ROWS).then(|| edge(At::new(l.row + 1, f.column), At::new(l.row + 1, l.column))));
        look(f.column.checked_sub(1).map(|c| edge(At::new(f.row, c), At::new(l.row, c))));
        look((l.column + 1 < COLUMNS).then(|| edge(At::new(f.row, l.column + 1), At::new(l.row, l.column + 1))));
        if next == area {
            break;
        }
        area = next;
    }
    area
}

/// The sum of the numbers above or to the left, or of every selected column.
fn sum() {
    let a = app();
    let name = if a.grammar.words == Words::German { "SUMME" } else { "SUM" };
    let formula = |area: Area| alloc::format!("={name}({area})");
    let area = a.board.selection.last();
    if !a.board.selection.is_single(a.sheet()) && area.rows() > 1 && area.last.row + 1 < ROWS {
        let area = a.sheet().used().and_then(|u| u.common(&area)).unwrap_or(area);
        a.doc.together(|doc| for column in area.first.column..=area.last.column {
            let part = Area::new(At::new(area.first.row, column), At::new(area.last.row, column));
            let _ = doc.type_in(a.sheet, At::new(area.last.row + 1, column), &formula(part), a.grammar);
        });
        a.board.selection = Selection::area(Area::new(At::new(area.last.row + 1, area.first.column), At::new(area.last.row + 1, area.last.column)));
        return changed();
    }
    let at = a.active();
    let number = |at: At| matches!(a.sheet().value(at), Value::Number(_));
    let up = (0..at.row).rev().take_while(|&row| number(At::new(row, at.column))).last();
    let left = (0..at.column).rev().take_while(|&column| number(At::new(at.row, column))).last();
    let text = match (up, left) {
        (Some(row), _) => formula(Area::new(At::new(row, at.column), At::new(at.row - 1, at.column))),
        (None, Some(column)) => formula(Area::new(At::new(at.row, column), At::new(at.row, at.column - 1))),
        // The cells are still to be chosen
        _ => alloc::format!("={name}("),
    };
    writing::begin(Some(&text), false);
}
